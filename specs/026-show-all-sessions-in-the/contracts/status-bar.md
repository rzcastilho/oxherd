# Contract: Status Bar Text

The value of `@oxherd_bar` for one session (the "attached" session of that bar). The model is built in `src/ui/session_bar.rs`; the tmux rendering is in `src/session_host/bar.rs`. Widths are terminal cells (`Span::width`).

## 1. Grammar (plain text, before styles and escaping)

```text
bar      = hints entries
hints    = <detach> " Detach  " <previous> " Prev  " <next> " Next  "
entries  = [ "<" N " " ] entry *( "  " entry ) [ " " N ">" ]
entry    = glyph " " name " " Status [ " · " project ]
glyph    = "◌" | "●" | "◆" | "◇" | "○"        ; Starting Working Waiting Idle Exited
Status   = "Starting" | "Working" | "Waiting" | "Idle" | "Exited"
```

- `<key>` is `Key::describe()`, the text of the bindings screen.
  - Example: `Ctrl+] Detach  Alt+, Prev  Alt+. Next  ` (FR-001, C-20).
- `name` is `Main` for Main, `display_host_name(handle)` for an Unassigned session, and the session name otherwise.
- `project` is `oxherd` for Main, `Unassigned` for an Unassigned session, and the project name otherwise. It is present **only** when two or more entries of the bar list share the `name` (FR-003).
- The hints are never cut.
- At Mono the attached entry is `[` entry `]`.

## 2. Window and counts (FR-006, C-19)

Let `W` be the client width, and let `avail = W − width(hints)`.

1. If every entry fits in `avail` with the separators, show all entries and no counts.
2. Otherwise, start the run with the attached entry. Repeat: try to add the right neighbour, then the left neighbour. A neighbour is added only if the width of the run, plus the separators, plus the counts that would still be needed (`"<N "` and `" N>"` for the current hidden numbers), is ≤ `avail`. Stop when neither neighbour fits.
3. If the attached entry alone does not fit in `avail` with the counts it needs, cut its text (whole characters) and add `…`, so that the entry, its pill or brackets (2 cells) and both counts take at most `avail` cells; the counts stay and `left` + visible + `right` still equals the list length. When `avail` has no room for the counts, cut the entry to fit alone and show no count.

Each count shows the number of entries hidden on its side. A side with a count of 0 shows nothing. The bar is always one line. The attached entry is always in the run (SC-001).

Examples at default keys (hints width 40):

| Sessions (attached in bold) | W | Bar after the hints |
|-----------------------------|---|---------------------|
| a, **b**, c | 120 | `● a Working  [◆ b Waiting]  ◇ c Idle` (the brackets appear at Mono only) |
| s1…s20, **s1** | 80 | `● s1 Working  ● s2 Working  ● s3 Working 17>` |
| s1…s20, **s20** | 80 | `<17 ● s18 Working  ● s19 Working  ● s20 Working` |
| one name of 60 cells | 60 | the cut entry ending in `…` |

The exact runs are fixed by unit tests. The table shows the shape only.

## 3. Styles per depth (FR-004, FR-005)

| Part | Rgb / Indexed256 | Mono |
|------|------------------|------|
| Detach key | `#[fg=<Background>,bg=<Accent>,bold] <key> #[default]` (pill, unchanged C-12) | `<key>` |
| `Detach  `, Prev and Next hints | default status style (`Text` on `Surface`) | plain |
| Entry, Starting | `#[fg=<Info>]…#[default]` | plain |
| Entry, Working | `#[fg=<Warning>]…#[default]` | plain |
| Entry, Waiting | `#[fg=<Danger>,bold]…#[default]` | plain |
| Entry, Idle | `#[fg=<Success>]…#[default]` | plain |
| Entry, Exited | `#[fg=<Muted>,dim]…#[default]` | plain |
| Attached entry | `#[fg=<Background>,bg=<Accent>,bold] <entry> #[default]` | `[<entry>]` |
| Counts | default status style | plain |

- Colours are `tmux_color(palette.color(role))` for `theme` at `depth`.
- At Mono, the value holds no `#[` at all.

## 4. Escaping (FR-009)

- Every name and every project is escaped `#` → `##` before it is placed in the value. `#{x}`, `#[bold]` and a lone `#` are then drawn as typed.
- The whole value goes through `escape_arg` when it is put in the argv, so a trailing `;` is sent as `\;` and is not read as a command separator.
- The style sequences of §3 are written by the renderer only. A name can never produce them.

## 5. Refresh (FR-007, FR-008)

- The bars are rebuilt from the model at every host poll while attached, and at every attach start.
- They are written with `set_bars` only when `BarFingerprint` changed ([data-model.md](../data-model.md)).
- With no change, there are 0 writes.
