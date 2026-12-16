# Contract: Status Pipeline (leaving Starting through readiness)

This contract covers FR-009, FR-012, and FR-020. Everything not named here (`step`, `target`,
`HOLD`, the wall-gap rule, the bell, the time in status) is unchanged from features 005, 006, and
012.

## 1. `status::observe` (new, `src/status/mod.rs`)

```rust
pub fn observe(
    status: SessionStatus,          // the displayed status of the session
    capabilities: Capabilities,     // of the session's adapter
    classification: Option<Classification>,  // `Observation.last`
    ready: bool,                    // `Observation.ready`
) -> Observed
```

The mapping is the table in [data-model.md](../data-model.md) "Observed mapping".
`App::observe` (`src/ui/mod.rs`) replaces its inline `match` with one call. No other caller is
added.

The invariants are covered by unit tests in `src/status/mod.rs`:

| # | Given | Then |
|---|---|---|
| P1 | `readiness: false`, any status and classification | Same result as the old mapping: `Detected`, `Undecidable`, or `NoDetection`. |
| P2 | `readiness: true`, `classification: None` | Same result as the old mapping: `Ready` or `NotReady`, at any status. |
| P3 | `readiness: true`, Starting, `ready: false`, any `Some(..)` | `NotReady` |
| P4 | `readiness: true`, Starting, `ready: true`, `Some(Detected(s))` | `Detected(s)` |
| P5 | `readiness: true`, Starting, `ready: true`, `Some(Undecidable)` | `Ready` |
| P6 | `readiness: true`, not Starting, `Some(v)` | The `classify` result alone. `ready` is ignored. |

## 2. Displayed outcomes (through the unchanged `step`)

| Scenario (full-mode Antigravity) | Displayed | Bell |
|---|---|---|
| Starting, login or trust choice (not ready) held for any time | Starting (then ` slow start` per 005) | none |
| Starting, `ready-empty` ×2 | Idle | none (from Starting) |
| Starting, ready unknown shape ×2 | Working ` ?` | none |
| Working, `waiting-permission-command` ×2 | Waiting | one, when the bell is on and the session is decided |
| Working, `ready-empty` ×2 | Idle | per the 006 Idle rule |
| Waiting, `working-activity` ×2 | Working | none |
| Any status, `unknown-shape` ×2 (not Starting) | Working ` ?` | none |
| Working, alternating Working and Idle screens, each held for one observation | Working, unchanged | none (SC-006) |

| Scenario (reduced-mode Antigravity) | Displayed | Bell |
|---|---|---|
| Starting, not ready | Starting | none |
| Starting, ready ×2 | Working ` reduced status` | none |
| Working, any sample, including permission and finished turn | Working ` reduced status` | none |
| Process ends | Exited | none |

## 3. Delivery and Quick prompt (unchanged code, new answers)

- A held prompt is due at `delivery_status(capabilities)`. In full mode that is the first
  displayed Idle. In reduced mode it is the first displayed Working after readiness. The prompt is
  never delivered while Waiting. It is delivered once and verbatim, also across a restart and an
  injected save failure (SC-008).
- The Quick prompt selection warning reads `Observation.selection`, which comes from
  `is_selection_dialog`. In full mode it is true on every Waiting screen. In reduced mode it is
  never true.
- The jump key visits `SessionStatus::Waiting` rows. Full-mode Antigravity rows are targets.
  Reduced-mode rows never are.
