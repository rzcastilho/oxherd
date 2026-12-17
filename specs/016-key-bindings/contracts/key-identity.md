# Contract: Key identity, key names, and the Detach set

**Feature**: 016 key bindings | **Module**: `src/ui/keys.rs` | **Decisions**: KB-03, KB-04, KB-11

One rule decides what "the same key" is, everywhere: in the capture, in the conflict check, on the
main list, in the final-output views, and for Detach (FR-017).

## 1. Normalization (`Key::from_event`)

Input: a crossterm `KeyEvent`. Output: `Some(Key)` or `None` (the press is not a key; it is
ignored and never ends a capture).

Applied in this order:

| Step | Input | Result |
|---|---|---|
| N1 | `kind` is `Release` or `Repeat` | `None` |
| N2 | modifiers contain `SUPER`, `HYPER`, or `META` | `None` |
| N3 | `BackTab` | `Tab` + `SHIFT` (plus the other modifiers) |
| N4 | `Ctrl` + `m` / `i` / `h` / `[` (any letter case) | `Enter` / `Tab` / `Backspace` / `Esc`; `CONTROL` dropped, `ALT` and `SHIFT` kept |
| N5 | `Ctrl` + `4` / `5` / `6` / `7` | `Ctrl` + `\` / `]` / `^` / `_` |
| N6 | `Ctrl` + letter | letter lower-cased; `SHIFT` dropped |
| N7 | `Char(c)` with `SHIFT`, no `CONTROL`, `c` lower-case ASCII letter | `c` upper-cased |
| N8 | any `Char(_)` (Space included) | `SHIFT` dropped |
| N9 | `F(n)` with `n > 12`, `Modifier(_)`, `CapsLock`, `ScrollLock`, `NumLock`, `PrintScreen`, `Pause`, `Menu`, `KeypadBegin`, `Media(_)`, `Null` | `None` |
| N10 | anything else | the code and modifiers as they are |

Required examples (unit-tested as a table):

| Press | Key |
|---|---|
| `X`, `X`+Shift, `x`+Shift | `X` |
| `x` | `x` (≠ `X`) |
| `?`, `?`+Shift | `?` |
| `Ctrl+]`, `Ctrl+5` | `Ctrl+]` |
| `Ctrl+\`, `Ctrl+4` | `Ctrl+\` |
| `Ctrl+a`, `Ctrl+A`, `Ctrl+Shift+a` | `Ctrl+a` |
| `Ctrl+m`, `Enter` | `Enter` |
| `Ctrl+i`, `Tab` | `Tab` |
| `BackTab`, `Shift+Tab` | `Shift+Tab` |
| `Ctrl+h`, `Backspace` | `Backspace` |
| `Ctrl+[`, `Esc` | `Esc` |
| `Ctrl+Space` (byte 0x00) | `Ctrl+Space` |
| `Shift+Space` | `Space` |
| `Shift+Up` | `Shift+Up` (≠ `Up`) |
| `Modifier(LeftShift)`, `F13`, `CapsLock` | `None` |
| release or repeat of anything | `None` |

## 2. Key names (`Key::describe`, `Key::parse`)

Grammar of a key text:

```text
key       = [ "Ctrl+" ] [ "Alt+" ] ( char | [ "Shift+" ] named )
named     = "Enter" | "Tab" | "Space" | "Backspace" | "Del" | "Esc" | "Up" | "Down" | "Left"
          | "Right" | "Home" | "End" | "PageUp" | "PageDown" | "Insert" | "F1" … "F12"
char      = one printable character, not a space
```

Rules:

- `Shift+` is never written before a `char` (the character shows it) and never before `Space`.
- With `Ctrl+`, a letter `char` is lower-case (`Ctrl+a`, never `Ctrl+A`).
- `Ctrl+` with `m`, `i`, `h`, `[`, `4`, `5`, `6`, `7` is never written (N4, N5 fold them).
- `parse` accepts only texts that `describe` produces: `parse("Shift+X")`, `parse("Ctrl+A")`,
  `parse("Ctrl+5")`, `parse("Page Up")`, `parse("Return")`, `parse("")` are all `None`.
- The text is the same on Linux and macOS (no `cfg`).

Round-trip property (unit test over every named key × every modifier subset, and over the ASCII
printable characters × `{none, Ctrl, Alt, Ctrl+Alt}`): for every `k` produced by `from_event`,
`parse(describe(k)) == Some(k)`.

## 3. Reserved keys

- `Ctrl+c` (exactly `Char('c')` + `CONTROL` after normalization) can never be bound.
- `Esc` can never be bound; it cancels the capture.
- `Ctrl+C` outside a capture keeps its existing meaning: force-quit from every mode except
  Settings (unchanged `is_force_quit`).

## 4. The Detach set (`Key::is_detach_capable`)

A key may be Detach when it is one of:

| Class | Keys | tmux name |
|---|---|---|
| D1 | `Ctrl+<x>`, `x` ∈ `a`–`z` minus `c`, `h`, `i`, `m` | `C-<x>` |
| D1 | `Ctrl+Space`, `Ctrl+\`, `Ctrl+]`, `Ctrl+^`, `Ctrl+_` | `C-Space`, `C-\`, `C-]`, `C-^`, `C-_` |
| D1′ | `Ctrl+Alt+<x>` for any D1 key, and `Ctrl+Alt+c` | `C-M-<x>` |
| D2 | `Alt+<c>`, `c` printable ASCII except `[` and `O` | `M-<c>` |
| D2 | `Alt+Space` | `M-Space` |
| D3 | `F1`…`F12` with any subset of Ctrl, Alt, Shift | `[C-][M-][S-]F<n>` |

Everything else is refused with M-KB-DETACH
([key-bindings-screen.md](./key-bindings-screen.md) §5), including:

- `Ctrl+c` — refused earlier with M-KB-RESERVED (outcome order, §4 of that contract).
- Character keys with or without Shift; `Space`.
- Enter, Tab, Backspace, Del, Esc, arrows, Home, End, PageUp, PageDown, Insert — with **any**
  modifiers — and their legacy Ctrl forms (folded by N4).
- `Ctrl` with a character that has no control byte (`Ctrl+1`, `Ctrl+;`, `Ctrl+,`).
- `Alt+[`, `Alt+O`, non-ASCII characters with Alt.

Every key of the set has a tmux name (unit test: `tmux_key_name(k).is_some()` for every `k` in
the set, enumerated). The set may only shrink if the integration check in
[session-host-detach.md](./session-host-detach.md) §4 fails for a class.
