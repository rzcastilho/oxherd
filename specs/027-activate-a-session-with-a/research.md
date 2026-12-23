# Research: Activate A Session With A Mouse Click On The Bottom Bar

Phase 0 of [plan.md](./plan.md). Each item gives the decision, the rationale, and the alternatives considered. The throwaway checks ran on 2026-12-23 against the container's tmux 3.3a. Each used a private socket (`tmux -L oxplan-<pid> -f /dev/null`), and each server was killed afterwards.

## R1 Clickable regions: tmux user ranges, minimum tmux 3.4

**Decision**: wrap each clickable entry of `@oxherd_bar` in `#[range=user|<token>]…#[norange]`. Bind `MouseDown1Status` in each per-session key table, and read `#{mouse_status_range}` there. The minimum host version is **3.4**.

**Rationale**:
- tmux 3.4 added user ranges (`range=user|X`, X of at most 15 bytes) and the `mouse_status_range` format. A press inside a user range produces the key `MouseDown1Status`, and the format holds X.
- A press outside every range on a custom `status-left` produces no bound key, so gaps do nothing.
- Checked on tmux 3.3a:
  - the binary has only the range words `left`, `right` and `window` (`strings $(which tmux)` shows `range=`, `norange` and the numeric `range %d|%u` log lines);
  - `display -p '#{mouse_status_range}'` expands to an empty string;
  - `set -g status-left '#[range=user|s1]A#[norange] B'` is accepted (exit 0), but 3.3a cannot draw a user range.

  So 3.3a cannot carry the feature.
- The README says oxherd is "developed and tested with tmux 3.4". CI installs Ubuntu's tmux (3.4 on ubuntu-latest, 24.04) and Homebrew's tmux (≥ 3.5).

**Alternatives considered**:
- A column computed from the bar layout by the manager. While attached, the tmux client owns the terminal, so the manager receives no mouse events. That design would also need the manager running (it breaks C-11).
- Session ranges (`range=session|$id`). The value `$id` holds `$`, which FR-011 forbids, and it is not mapped through a token (C-16).
- Window ranges. oxherd uses one window per session, and the windows of other sessions are not in this session's window list.

## R2 Binding shape and quoting

**Decision**: one binding per per-session key table, written as an argv list:

```text
bind-key -T oxherd-<h> MouseDown1Status \
  if-shell -F '#{&&:#{==:#{mouse_status_range},<tok1>},#{N/s:<fmt handle1>}}' 'switch-client -t "=<handle1>"' '\;' \
  if-shell -F '#{&&:#{==:#{mouse_status_range},<tok2>},#{N/s:<fmt handle2>}}' 'switch-client -t "=<handle2>"' ...
```

- `'\;'` is one argv word, so the separator belongs to the binding and does not end `bind-key`.
- The nested command string is parsed by tmux. The handle inside it goes through `escape_arg` (for a trailing `;`) and then the new `config::quote_word`: wrap in `"`, and escape `\` as `\\`, `"` as `\"`, and `$` as `\$`.
- The `=` exact-match prefix stays inside the quotes.
- The condition also tests that the target session still exists: `#{N/s:<name>}` (tmux 3.2 or newer) is `1` only when a session with exactly that name exists. A token still mapped to a session that was removed after the last `set_bars` makes the condition false, so nothing runs and tmux shows no `can't find session` message (FR-011, acceptance scenario 6). The handle in the condition is format text, so the new `config::format_literal` escapes `#` as `##`, `,` as `#,` and `}` as `#}`. The condition is one argv word that tmux expands as a format and never parses as a command, and it ends with `}`, so it needs no `quote_word` and no `escape_arg`. Manager handles (`oxherd-<id>`, `oxherd-main`) contain none of these characters; only Unassigned host names can.

**Rationale**:
- A flat list keeps one quoting level whatever the number of entries. Only one condition can be true, because tokens are unique in a bar. After a `switch-client`, the next conditions test the same token and stay false.
- Checked on tmux 3.3a:
  - `list-keys -T oxherd-t` printed the binding back with the two `if-shell` commands and `\;` between them.
  - With a session named `a'b#|], c"d`, `if-shell -F 1 'has-session -t "=a'"'"'b#|], c\"d"'` exited 0.
  - `has-session -t "=a'b#{x}"` reported `can't find session: a'b#{x}`, so `#{…}` inside the quoted word is not expanded.
  - Unquoted, a session name with a trailing `;` became a separator (`unknown command`), which confirms that `escape_arg` is still needed.
  - `display -p` printed `1` for `#{N/s:keep}`, `#{N/s:a##b}`, `#{N/s:x#,y}`, `#{N/s:a#}b}` and `#{N/s:a'b##|], c"d}` (sessions `keep`, `a#b`, `x,y`, `a}b`, `a'b#|], c"d`), and `0` for `#{N/s:gone}` and for the prefix `#{N/s:ke}`, so the test is an exact name match.
  - `#{&&:#{==:tok,tok},#{N/s:gone}}` printed `0`, and `if-shell -F` with it ran nothing and left no message in `show-messages`. The same condition with `keep` printed `1` and ran its command. A binding with the guarded pairs was accepted and printed back by `list-keys`.

**Alternatives considered**:
- Nested `if-shell` else-branches: the quoting depth grows with every entry.
- `switch-client -t '#{@oxherd_map_#{mouse_status_range}}'`: a format-expanded target is not a documented guarantee (feature 026 P-A1).
- `run-shell` with a lookup: it spawns a shell per click and puts a shell inside the host.

## R3 Region token form

**Decision**:
- Main: `m`.
- A session that the manager created (`Handle::of(id)`): `s` plus the id in lowercase base 36. `u64::MAX` gives 13 digits, so the token has at most 14 characters.
- An Unassigned session (`Handle::listed`): `u` plus a serial in base 36, from `RegionTokens` (a `BTreeMap<Handle, RegionToken>` and a `u64` counter on `App`). The serial is given the first time the handle enters a bar and is never reused in the run.
- `RegionToken::new(&str) -> Option<RegionToken>` accepts only `[0-9a-z]`, 1 to 15 characters.

**Rationale**:
- Tokens are stable for a session's life. If tmux draws the status line just before or after a `set_bars`, a token still names the same session (C-7).
- No token holds name text (C-16).
- The prefixes `m`, `s` and `u` keep the three families apart.

**Alternatives considered**:
- Position in the bar: forbidden (C-7).
- A hash of the host name: it is derived from name text and can collide.
- The tmux session id `$n`: not alphanumeric.

## R4 Version gate

**Decision**:
- `SessionHost::probe` keeps the stdout of `tmux -V`, and `SessionHostStatus::Available` gains `version: Option<HostVersion>`.
- `HostVersion::parse(stdout)` accepts `tmux <major>.<minor>[<letters>]` and `tmux next-<major>.<minor>`, after trimming. It returns `None` for `tmux master`, `tmux openbsd-*`, empty output, or anything else.
- `has_status_clicks()` is `(major, minor) >= (3, 4)`.

**Rationale**:
- The probe already runs `-V` (C-22), so there is no extra process.
- A `next-3.6` build is newer than 3.5. `master` and `openbsd-*` have no number to compare, so they count as below the minimum (C-22: output that cannot be parsed).

**Alternatives considered**:
- Probing the capability with a throwaway `display -p '#{mouse_status_range}'`. It needs a running server, and the result is empty on both old and new versions when no click happened.

## R5 Effective mouse and where it is decided

**Decision**:
- `HostMouse { On, Off }` in `session_host`.
- The UI computes `On` only when `settings.mouse_enabled && host_status_clicks`. The capability is read once at launch from `SessionHostStatus::Available { version, .. }`.
- `create` gets it in `CreateRequest.mouse`, `attach` gets a new `mouse: HostMouse` argument, and every `SessionBar` gets `clickable: bool`, set to the same value.
- `CHAIN` gets a `MOUSE_SLOT` in `set-option -g mouse <slot>`.
- `session_key_table` gets `mouse` and the click pairs, and writes the `MouseDown1Status` binding last, only when `On`. The table is cleared with `unbind-key -a` before its bindings, as today, so a binding from an earlier attach with Mouse on is removed (FR-007).

**Rationale**:
- With `Off`, every argv equals today's argv word for word. The existing tests `host_config_default_equals_the_former_chain` and the per-session table tests keep passing (SC-003, SC-005).
- The setting applies at the next create or attach, as the key settings do (C-4).

**Alternatives considered**:
- `set -g mouse on` always, with only the binding gated. That changes pane behaviour with Mouse off (FR-005).
- A root-table click binding. It is not needed, because tmux uses the session's `key-table` as the client's default table and does not fall back to root (C-17).

## R6 Pane passthrough with `mouse on` and no pane bindings

**Decision**: bind no pane, wheel, drag, release or menu mouse key in any table. The existing `unbind-key -a` for `root`, `prefix`, `copy-mode`, `copy-mode-vi` and `move` removes the tmux defaults (`MouseDown1Pane`, `MouseDrag1Pane`, `WheelUpPane`, `MouseDown3Pane` and the others).

**Rationale**:
- With no binding, tmux forwards a mouse key over a pane to that pane only when the pane's program enabled a mouse mode. The agent's own mouse use therefore keeps working (C-6), and a pane without a mouse mode gets nothing (C-20).
- A status-line mouse key is never forwarded to the pane, because it is not over the pane. Other buttons, a release, a drag and Ctrl/Alt presses on the bar (`MouseDown3Status`, `MouseUp1Status`, `MouseDrag1Status`, `C-MouseDown1Status`, `M-MouseDown1Status`) are unbound and do nothing (C-3, C-18).
- Checked on a throwaway 3.3a host (the forwarding does not depend on 3.4): inner server with `mouse on` and `unbind-key -a` on `root`, `prefix`, `copy-mode` and `copy-mode-vi`, so `list-keys` held no mouse key; a client attached inside an outer throwaway server's pane; SGR press, release and wheel written with `send-keys -l`. A fake agent that wrote `\e[?1000h\e[?1006h` received `\e[<0;5;3M`, `\e[<0;5;3m` and `\e[<64;5;3M` unchanged, and its pane stayed out of any mode (`#{pane_in_mode}` = 0). A fake agent without mouse mode received nothing, and its pane stayed out of any mode. The e2e test T038 asserts the same on the container's 3.3a and on tmux ≥ 3.4 in CI. If a version breaks it, P-A6 excludes that version through `has_status_clicks`.

**Alternatives considered**:
- Binding `MouseDown1Pane send-keys -M` and similar keys. That breaks FR-009 (the status press must be the only mouse key bound).

## R7 Hit area

**Decision**:
- Only entries that are cycle members and not the attached session get a range. The range opens before the entry's style sequence and closes with `#[norange]` after the entry's `#[default]`, so it covers the full drawn text of the entry.
- At Mono, an unattached entry is plain text inside the range.
- The attached entry (pill or `[ ]`), the hints, the `<N ` and ` N>` counters and the two-space gaps are outside every range.

**Rationale**: C-19 and C-2. Range markup takes no columns, so `window()` widths and the visible text are unchanged (FR-012).

**Alternatives considered**: a range around the two gap spaces. C-19 says that gaps do nothing.

## R8 The manager follows a click

**Decision**: no new mechanism. The `attached_client` poll of feature 026 (500 ms) sees the client's new session and moves `App.attached`. The bell, status, hint and selection after Detach follow (FR-002, C-11).

**Rationale**: a click ends in the same `switch-client` as a key.

## R9 Architecture rule

**Decision**: add `mouse_option_and_click_binding_written_only_in_session_host_config` to `tests/architecture.rs`. It uses the existing `assert_only_in` for the needles `"MouseDown1Status"` and `"mouse_status_range"`, and for the needle `"-g", "mouse"` (the tmux option); all three may appear only in `src/session_host/config.rs`. The bare `"mouse"` is not a needle, because `src/ui/settings_screen.rs` uses it as the saved name of the setting. `mouse_sequences_written_only_in_ui_terminal` stays unchanged (C-10).

**Rationale**: this mirrors `tmux_key_names_are_written_only_in_session_host_config`. The range markup `range=user` sits in `bar.rs`, which already owns the style sequences. It is markup, not a binding.

## R10 Documentation

**Decision**:
- README Settings table, Mouse row: "Click to select, double-click to attach, wheel to scroll; while attached, click a session in the bottom bar to switch to it (tmux 3.4 or newer). With Mouse on, hold your terminal's bypass modifier (usually Shift) to select text in a session, and the mouse does nothing in a session whose tool does not use it."
- Help overlay, "Attached session" group: one line `Click a session in the bottom bar to switch to it (Mouse on). With Mouse on, hold your terminal's bypass modifier (usually Shift) to select text, and the mouse does nothing in a session whose tool does not use it.` The overlay wraps long descriptions (`help_lines`), so the length needs no layout change.

**Rationale**: C-21 and FR-016. The settings screen has no per-setting help text.

## R11 Real-host click test

**Decision**: C-23 option (a) without a new crate.
- `tests/tui_e2e.rs` already runs oxherd inside an outer private tmux server, and it writes SGR mouse reports to the nested client with `send-keys -l` and `click_bytes(column, row)`.
- The new e2e test attaches to the first of three sessions and finds the column of the third entry in the captured status row. It clicks there, then waits until the outer pane shows the third session's bar highlighted.
- The test branches on the parsed `tmux -V` version. On ≥ 3.4 it asserts the switch. On < 3.4 it asserts no switch and `#{mouse}` = `off`.
- `tests/sessions.rs` checks the bindings on a `HostGuard` server with `list-keys -T oxherd-<h>`. It runs each bound command through `if-shell -F 1 '<command>'` from a client-less `run`, with `has-session` in place of `switch-client` to check the target quoting. These checks run on 3.3a too.
- `tests/sessions.rs` also runs the real bound command against a real attached client on any tmux version (T020a). It reuses the outer-tmux client of the existing attach test, writes the attach chain with `HostMouse::On` through the library, reads the `MouseDown1Status` binding back with `list-keys`, puts a literal token in place of `#{mouse_status_range}`, and runs the command on the host. The client must move to the token's session. With an unmapped token, an empty token, or a removed handle, the client must stay and `show-messages` must hold no error. Only tmux's own range hit test (3.4) is left to CI. The fallback branch of the e2e test on < 3.4 is a regression guard, not a test that fails first.

**Rationale**: Constitution I and II. The harness exists and leaves no residue.

**Alternatives considered**: a pseudo-terminal crate. It is not needed, because the nested client already gives a real tmux client on a pty.
