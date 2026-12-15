# Contract: Main screen

Covers: FR-001 to FR-005, FR-009, FR-010, FR-015, US1, US2 (scenarios 2–4), US4 (scenario 3).

Rendering is verified with ratatui `TestBackend::assert_buffer_lines`. No colors or text styles
are used in this slice (themes are a later slice), so expected buffers are plain text.

## Layout (top to bottom)

| Region | Height | Content |
|---|---|---|
| List area | remaining rows | Empty list. The hint `Add a project to begin` is centered: row `floor((list_height - 1) / 2)` of the list area, starting column `floor((width - 22) / 2)` |
| Notice area | number of wrapped notice lines (0 when there are no notices) | Notices, `DamagedState` first, then `MissingTools`; each wrapped at word boundaries to the terminal width |
| Key summary | 1 (always the last row) | Built from key bindings: `q Quit`, left-aligned at column 0 |

Undersized terminals are out of scope for this slice.

## Example: 40×7, both tools present, valid state

```text
                                        
                                        
         Add a project to begin         
                                        
                                        
                                        
q Quit                                  
```

(List height 6 → hint row 2; width 40 → hint column 9.)

## Notice texts

### Exactly one tool missing (`MissingTools`)

```text
<Name> (<command>) not found: sessions using <Name> cannot be created; install it and restart oxherd
```

- Claude Code missing: `Claude Code (claude) not found: sessions using Claude Code cannot be created; install it and restart oxherd`
- Antigravity missing: `Antigravity (antigravity) not found: sessions using Antigravity cannot be created; install it and restart oxherd`

### Neither tool found (`MissingTools`)

```text
No supported agent tool found (Claude Code: claude, Antigravity: antigravity): no sessions can be created; install Claude Code or Antigravity and restart oxherd
```

### Both found

No `MissingTools` notice.

### Damaged state (`DamagedState`)

```text
Saved state could not be read; defaults were loaded. Damaged copy kept at <absolute path>
<underlying error, verbatim, one or more lines>
```

## Example: 60×8, Antigravity missing

```text
                                                            
                                                            
                   Add a project to begin                   
                                                            
                                                            
Antigravity (antigravity) not found: sessions using         
Antigravity cannot be created; install it and restart oxherd
q Quit                                                      
```

(List height 5 → hint row 2; width 60 → hint column 19.)

## Keys

| Key | Modifiers | Action | In summary | Remappable (later slice) |
|---|---|---|---|---|
| `q` | none | Quit | yes (`q Quit`) | yes |
| `c` | Ctrl | Quit | no | no |
| any other key press | any | Dismiss `DamagedState` notice | — | — |

- Only key **press** events act.
- Quit exits immediately: no confirmation, no further draw. It works while notices are shown.
- `Shift+q` (`Q`) is not Quit.
- Bindings are identical on Linux and macOS.

## Events

| Event | Effect |
|---|---|
| Resize | Redraw with the new size; hint re-centered; key summary stays on the last row |
| No input | Nothing happens (blocking read, no timer); the screen stays as drawn |
| Mouse, focus, paste | Ignored |

## Terminal lifecycle

| Moment | Operations, in order |
|---|---|
| Open (step 7) | install panic hook → enable raw mode → enter alternate screen → hide cursor |
| Quit / Ctrl+C / I/O error | leave alternate screen → disable raw mode → show cursor |
| Panic while open | panic hook runs the same restore, then the previous hook |

Restore is idempotent. Verified with a fake `TerminalControl` (call order), and end-to-end in a
throwaway tmux pane (`#{alternate_on}` is `0` and `#{cursor_flag}` is `1` after exit).
