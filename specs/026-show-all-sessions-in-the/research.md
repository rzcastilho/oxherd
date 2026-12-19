# Research: All Sessions In The Bottom Bar, And Switching Between Them Without Detaching

Phase 0 of [plan.md](./plan.md). Each item: decision, rationale, alternatives considered. Code references point to the state of `main` at commit `188e4a3`.

## R1. How the switch is done

- **Decision**: the host does the switch. Every session in the switch cycle (C-16) gets its own key table, `oxherd-<handle>`, which is set with `set-option -t =<handle>: key-table oxherd-<handle>`. The table binds:
  - Detach to `detach-client`;
  - Next to `switch-client -t =<next handle>`;
  - Previous to `switch-client -t =<previous handle>`.

  When the cycle has no other session, Next and Previous run `refresh-client -S`, a no-op that still takes the key away from the agent. The root table binds Detach as today, plus Next and Previous as the same no-op. This covers a session whose table is not written yet.
- **Rationale**:
  - The session option `key-table` sets the client's default table. An unmatched key in the default table is forwarded to the pane, as in root, so every key that is not a host key still reaches the agent (FR-017).
  - Verified on tmux 3.3a with a throwaway `-f /dev/null` server: `show-options -t =a: key-table` gives `key-table oxherd-a`, and `list-keys -T oxherd-a` lists the `switch-client -t =b` binding.
  - With a host-side switch, no manager process takes part, so C-13 holds.
  - A second fast press already resolves in the new session's table, so no step is lost or repeated (edge case "presses Next quickly").
  - No main-list frame can be drawn, because the manager's screen stays suspended (SC-003).
- **Alternatives considered**:
  - *Detach with a marker (`set -g @oxherd_switch next \; detach-client`) and an immediate re-attach by the manager.* It keeps all logic in the manager, but it fails C-13: with the manager gone, the key drops the developer to the shell. It also costs a client restart per press.
  - *One root binding with a format target (`switch-client -t '#{@oxherd_next}'`).* It is simpler, but format expansion of `-t` is not documented as guaranteed on tmux 3.3a.
  - *tmux `switch-client -n` / `-p`.* These follow tmux's session name order and cannot skip Exited, stopping or non-Working Unassigned sessions (C-16).

## R2. Where the bar text lives in the host

- **Decision**: a per-session user option `@oxherd_bar` holds the complete status-left text for that session as the attached one. That text is the hints, then the windowed entries, with that session's entry highlighted. `status-left` is `#{@oxherd_bar}` at every depth. The `@oxherd_hint` option and the `#{s/ .*//:…}` pill split in `config::status_left` are replaced.
- **Rationale**:
  - Highlight and window depend on which session is attached. Precomputing them per session means a host-side switch shows a correct bar at once, before the manager's next poll.
  - Style sequences `#[…]` in the value are applied when the status line is drawn, and `##` is drawn as `#`. This is the behaviour the existing `escape_hint` (`config.rs:169`) relies on.
  - The pill split assumed the hint starts with one key word. With three hints and many entries, the manager is a cleaner owner of the layout.
- **Alternatives considered**:
  - *One global `@oxherd_bar` rewritten after a switch.* The highlight would lag up to one poll, and it would be wrong while the manager is not running.
  - *tmux conditionals per entry (`#{?#{==:#{session_name},h},…}`).* Escaping names inside conditionals (commas, braces) is fragile, and it does not solve windowing.

## R3. How the manager learns the attached session and the width

- **Decision**: a new gateway method, `attached_client(pid) -> Option<ClientView { session, width }>`, runs `list-clients -F '#{client_pid} #{client_session} #{client_width}'` and picks the line whose pid is the spawned foreground client (`AttachClient::pid()`).
  - It is called from `wait_for_client` at the host poll cadence (`SessionTiming.poll`, 500 ms), not at every `attach_check` (50 ms).
  - A changed session moves `App.attached`.
  - `None` (no such client) leaves the attached session unchanged. The loop ends when `try_wait` reports the exit.
- **Rationale**:
  - Matching by pid ignores any other client on the private server.
  - One `list-clients` per poll is cheap next to the existing `list-panes` call and keeps idle CPU under 2 % (SC-009).
  - The 500 ms poll plus an immediate write is inside the 2 s budget (SC-002).
- **Alternatives considered**:
  - *A tmux hook (`client-session-changed`) that writes a marker.* The manager would still need to poll the marker, and it adds host-side state.
  - *Polling at `attach_check` (50 ms).* It is ten times the process spawns for no visible gain.

## R4. The pure model: bar list, cycle, entries, window

- **Decision**: a new module `src/ui/session_bar.rs` (pure, no I/O) holds:
  - `bar_list(app)`: Main if present, then `App::list_order()` sessions (fold-independent, `src/ui/mod.rs:3657`), then `unassigned.rows()`.
  - `switch_cycle(list, stopping, unassigned_stops)`: drops Exited sessions (Main included), sessions in `App.stopping` or `App.unassigned_stops`, and Unassigned sessions that are not Working.
  - `entry_text`: `<glyph> <name> <Status>`. The glyph is from `render::status_symbol` (`src/ui/render.rs:1738`), with the static `◌` for Starting. The status word is capitalized.
  - `with_suffixes`: ` · <project>` for every entry whose name is shared.
  - `window(entries, attached, width_left)`: the widest run around the attached entry, with `<N ` / ` N>` counts.

  Cell widths come from `ratatui::text::Span::width`.
- **Rationale**:
  - The functions are deterministic and table-testable (Constitution II).
  - The main list's glyph and word helpers are reused, so the bar and the list never disagree (C-17).
  - ratatui already depends on `unicode-width`, so no new crate is needed.
- **Window algorithm**:
  1. Start with the attached entry.
  2. Alternately try to add the right neighbour and then the left one, while the run plus the separators plus the counts that would be needed still fit.
  3. Stop when neither side fits.

  If even the attached entry does not fit, cut it to `width_left − 1` cells and add `…`, then add the counts only if they still fit. This is deterministic and always holds the attached entry (SC-001).
- **Alternatives considered**:
  - *Letting tmux truncate `status-left`.* tmux cuts from the right, so the attached entry and the counts can be lost.
  - *Putting the windowing in `session_host`.* The width logic is not tmux-specific and is easier to test beside the model.

## R5. Default switch keys versus the agent tools (C-6)

- **Decision**: keep `Alt+.` (Next session) and `Alt+,` (Previous session).
- **Rationale**: the documented keys were read on 2026-12-19.
  - Claude Code ([Interactive mode](https://code.claude.com/docs/en/interactive-mode)) documents the Alt shortcuts `Alt+B`, `Alt+D`, `Alt+F`, `Alt+M`, `Alt+O`, `Alt+P`, `Alt+T`, `Alt+V`, `Alt+Y`, `Alt+Up` and `Alt+Down`, plus `Option+Enter` and `Option+Delete`.
  - The Antigravity CLI ([cheat sheet](https://antigravity.google/docs/cheatsheet/)) documents `Alt+M`, `Alt+J`, `Alt+S`, `Alt+X`, `Alt+V`, `Alt+Enter`, `Alt+Up`, `Alt+Down`, `Ctrl+Alt+[`, `Ctrl+Alt+]`, and the F-keys `F2`, `F4`, `F5`, `F6` and `F7`.
  - Neither documents `Alt+.`, `Alt+,`, `Alt+>`, `Alt+<`, `F11` or `F12`, so the defaults and the fallbacks of C-11 are free.
  - Both keys pass `Key::is_detach_capable` (`src/ui/keys.rs:357`; Alt plus a graphic character other than `[` and `O`), and map to `M-.` and `M-,`.
- **Alternatives considered**: `Alt+n` / `Alt+p`. These are close to `Alt+P` of Claude Code (model picker) and to readline history conventions.
- **Residual risk**: tools change their keys. The developer can rebind both keys (FR-015).

## R6. Key actions, validation and screens

- **Decision**:
  - `Action::NextSession` and `Action::PreviousSession` are added after `Action::Detach`, so `Action::ALL` grows from 16 to 18. Rows: `Next session` and `Previous session`. Stored ids: `next_session` and `previous_session`. Labels are added in the key summary.
  - `Action::is_host()` is true for the three host actions, and `is_main_list()` becomes `!is_host()`. `holder_of` keeps filtering main-list actions, so a switch key may equal a main-list key (C-22).
  - `Key::is_detach_capable` is renamed `is_host_capable`.
  - `validate()` rule 2 applies to all three host actions: exactly one key, host-capable. A new rule refuses two host actions that share a key.
  - In `bindings_screen::captured`:
    - the host-capable refusal uses `action.row_name()`;
    - a new `host_holder_of(key)` refuses a clash among the three keys;
    - each refusal ends with "Nothing changed."
  - The help group "Attached session" lists Detach, Next session and Previous session, with the descriptions "Go to the next session without detaching" and "Go to the previous session without detaching".
- **Rationale**: this follows the Detach precedent of feature 016 and the C-8, C-22 and C-23 rules.
- **Alternatives considered**: a separate settings section for host keys. It would duplicate the screen, and the spec places the rows right after Detach.

## R7. Saved state

- **Decision**: bump `CURRENT_VERSION` from 16 to 17. Add `if found <= 16 { insert_switch_keys(..) }` to the catch-all migration arm of `store::load`. The arm `11 =>` also gets the insert, as for the earlier inserts.
  - For each new id that is missing, take the first key of its fallback list that is not held by Detach or by the other switch key:
    - Next: `Alt+.`, `Alt+>`, `F12`.
    - Previous: `Alt+,`, `Alt+<`, `F11`.
  - Next is resolved first, then Previous.
  - The file is not rewritten at load. The first change writes v17.
  - `9 | 10` and `3..=8` already insert full defaults.
- **Rationale**:
  - `KeyBindings::from_stored` refuses a missing id, so a v16 file without migration would be treated as damaged.
  - Without the bump, a v16 build would read a v17 file as having an "unknown action" and move it aside. With the bump it takes the `Newer` path and leaves the file unchanged.
  - The precedent is `insert_diagnostics_key` (v11 → v12, commit `6bd2823`).
- **Alternatives considered**: optional fields with serde defaults. This is rejected for the newer-build safety reason above.

## R8. Attached-state bookkeeping after a switch

- **Decision**:
  - A new `App.attached: Option<Attachment>`, where `enum Attachment { Session(SessionId), Main, Unassigned(Handle) }`.
  - `perform`, `perform_unassigned` and `perform_main` share one loop, which returns the last attachment.
  - On a switch: `bell.attach_started(new ringer)` (Session or Main; Unassigned never rings, as today), and `main_attached = (new == Main)`.
  - `live_before` is taken for the new target, which is always true for a switchable session.
  - After the client exits, the variant's existing `after_attach*` runs for the last attachment, and `bell.detached(last, now + detach_quiet)` is called.
  - The selection moves to the last attachment's row: `Selected::Session`, `Selected::Main` or `Selected::Unassigned`. When the session's project is folded, it moves to that project's header (P-A4).
- **Rationale**: one owner of "attached" means the bell, the status, the hint and the selection cannot disagree (FR-012, SC-004). `BellState.attached` already holds a single ringer, so the previous session stops counting as attached at once.
- **Alternatives considered**: keeping three `perform*` functions and passing a mutable handle. That spreads the switch logic three times.

## R9. Write-on-change and refresh triggers

- **Decision**: the manager keeps a last-written fingerprint: the `Vec<SessionBar>` value plus `HostKeys` plus the width. At each poll inside `wait_for_client`, it rebuilds the bars from the model and calls `set_bars` only when the fingerprint differs.
  - Creates, deletes, renames and status changes all reach the model through the existing poll and control paths, so they are picked up without new triggers.
  - The attach chain itself carries the first set of bars, so the bar is right from the first frame.
- **Rationale**: FR-008 forbids writes without a change. An unchanged session gets zero tmux writes, so idle CPU stays at today's level plus one `list-clients` per poll.
- **Alternatives considered**: writing at every poll. This costs a process per poll for no change, and the risk to the 2 % budget grows with sessions.

## R10. Escaping and depth rendering

- **Decision**: `session_host::bar::render(bar, theme, depth) -> String`.
  - Every name and project is escaped with `#` → `##`.
  - The whole value goes through `escape_arg` (a trailing `;` → `\;`) when it is placed in the tmux argv.
  - At Rgb and Indexed256:
    - the Detach key is a pill, `#[fg=<Background>,bg=<Accent>,bold] <key> #[default]`;
    - the switch hints use the default status style;
    - each entry uses `#[fg=<role>]`, plus `bold` for Waiting or `dim` for Exited (the `ink_style` table, `render.rs:454`), followed by `#[default]`;
    - the attached entry is the pill.
  - At Mono, no `#[…]` is written at all, and the attached entry is `[<entry>]`.
- **Rationale**: the escaping and colour helpers are the existing `config::escape_hint`, `escape_arg` and `tmux_color` (FR-009, FR-005). One renderer keeps every tmux-specific string inside `session_host`.
- **Alternatives considered**: sending names through `set-option -F`. That expands formats in names, which is the opposite of what is wanted.
