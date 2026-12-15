# Contract: Main Screen — session row note

This contract extends the "Session row" section of the 005/012 main-screen contract. Every other
part of the screen is unchanged: the header counts, the symbols, the labels, the preview, the
jump key, the notices, and the Quick prompt panel.

## 1. Row head

```text
{marker}    {symbol} {label}{flag}  {name}  {tool}  {location}[  stopping…]  {time}
```

`flag` is chosen in this order. The first match wins.

| # | Condition | `flag` |
|---|---|---|
| 1 | `status == Working` and the session's adapter declares `idle: false` | ` reduced status` |
| 2 | `status == Working` and the observation is low-confidence | ` ?` |
| 3 | `status == Starting` and slow start | ` slow start` |
| 4 | otherwise | empty |

- "The adapter declares `idle: false`" is `status::reduced_status((services.adapter)(session.tool))`.
  It is computed at render time, never stored, and correct before any observation.
- The note is text. No color or style is used (the 005 rule).
- The flag belongs to the head. Narrowing drops the time, then the tool, then the location, then
  cuts the name. It never drops the flag. Only clipping at the right edge, of a row that is too
  wide even after narrowing, can cut it.

## 2. Examples (110 columns)

```text
      ● Working reduced status  agy  Antigravity  project dir  12s     # reduced mode
      ● Working ?  agy  Antigravity  project dir  12s                  # full mode, unknown screen
      ◆ Waiting  agy  Antigravity  project dir  3s                     # full mode, permission request
      ◇ Idle  agy  Antigravity  project dir  1m                        # full mode, finished turn
      ● Working  s  Claude Code  project dir  0s                       # Claude Code, unchanged
```

At 30 columns, a reduced Working row keeps `●  Working reduced status` before the name is cut.
The exact snapshot is fixed by `src/ui/render.rs` tests.

## 3. Snapshot checks (`src/ui/render.rs`)

- `reduced_status_note_on_working_row_without_idle`. It uses the readiness fake, which declares
  `idle: false`. Rows are Working, with and without `low_confidence`, and both show
  ` reduced status`.
- `no_reduced_note_with_idle`. It uses the scripted fake, which declares `idle: true`. The rows
  show ` ?` or nothing, exactly as today.
- `reduced_note_only_on_working`. Starting, Waiting, Idle, and Exited rows of an `idle: false`
  adapter carry no note.
- `reduced_note_survives_narrowing`. It walks the widths that drop the time, the tool, the
  location, and the name, as `low_confidence_flag_survives_narrowing` does.
- Existing snapshots are expected to stay as they are, because no existing render test draws a
  Working row through an `idle: false` adapter:
  - `antigravity_rows_snapshot` and `low_confidence_flag_*` call `session_line` with explicit
    `Flags`, and the new `reduced` field defaults to `false`;
  - `draw` uses `services()`, whose scripted fake declares `idle: true`.

  If implementation finds a snapshot that draws a Working row through an `idle: false` fake, its
  change from ` ?` to ` reduced status` is the allowed changed check of Clarifications.
  `antigravity_rows_snapshot` gains a `reduced` case.
