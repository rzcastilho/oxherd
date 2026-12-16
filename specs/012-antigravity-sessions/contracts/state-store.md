# Contract: Saved State — Format Version 8

**Feature**: `012-antigravity-sessions`. It amends the state-store contracts of 003 to 011 (latest
format 7, from 007). Covers FR-006, SC-007. Research: AG-12.

## 1. Format

- `CURRENT_VERSION = 8`. Every write is version 8, with the same fields as version 7.
- A version-8 file has no new field. The only difference from version 7: `sessions[i].tool` may
  be `"antigravity"`.

## 2. Load classification (amended)

| File | Result |
|---|---|
| version 1 to 7, valid under its version's rules | loads with no loss (unchanged rules per version) and is **not rewritten** until the first change |
| version 1 to 7 with `"tool": "antigravity"` | **damaged** (unchanged): `sessions[i]: "tool" "antigravity" is not a supported tool` |
| version 8 with `"tool": "claude"` or `"antigravity"` | loads |
| version 8 with any other tool id | damaged: `sessions[i]: "tool" "<id>" is not a supported tool` |
| version > 8 | `Newer`: the file is left untouched and launch fails with the existing message (`supported: 8`) |

Damaged files are moved aside and defaults are loaded, as today (constitution III).

## 3. Never stored

No credentials and no environment names or values. No agent output. No prompt text other than a
`pending_prompt` until it is delivered or discarded (unchanged). SC-007 is checked by an
integration test: after a scripted Antigravity run with a marker environment variable
`OXHERD_TEST_SECRET=<random>`, neither `state.json` nor any file under the state directory
contains the marker value or the fake's output text.

## 4. Tests

| Test | Where |
|---|---|
| A version-7 file loads unchanged and is not rewritten | `src/store/mod.rs` unit (existing fixtures; the assertions on the written version change from 7 to 8) |
| A version-8 file with an `antigravity` session round-trips byte-stable | `src/store/mod.rs` unit and `tests/state_store.rs` |
| A version-8 file with `"tool": "codex"` is damaged with the text above | `tests/state_store.rs` (new case) |
| A version-7 file with `antigravity` is still damaged | `tests/state_store.rs` existing `"tool"` case, unchanged |
| A version-9 file is `Newer` and untouched | `tests/state_store.rs` (the existing newer-file case: its `{"version":8}` fixture becomes `{"version":9}` and `supported: 7` becomes `supported: 8`, here and in `src/launch.rs` tests) |
