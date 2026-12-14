# Contract: Session-count provider

Covers: FR-009, FR-010, FR-014, FR-015, US2 scenario 1, US3 scenarios 3–4, clarify Q1.

Internal Rust interface (module `src/session_counts.rs`). It fixes the shape now so the sessions
slice replaces only the implementation.

```rust
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StatusCounts {
    pub starting: u32,
    pub working: u32,
    pub waiting: u32,
    pub idle: u32,
    pub exited: u32,
}

impl StatusCounts {
    /// Sum of the five counts, as u64 so it cannot overflow.
    pub fn total(&self) -> u64;
}

pub trait SessionCounts {
    /// Counts for one project; an unknown id yields all zeros.
    fn counts(&self, project: ProjectId) -> StatusCounts;
}

/// Production provider in this slice: every count of every project is zero.
pub struct NoSessions;
```

## Rules

| Rule | Detail |
|---|---|
| Order | Always Starting, Working, Waiting, Idle, Exited — in the struct, the header, and tests |
| Storage | Never written to saved state; never cached across events |
| Calls | Once per visible header per draw; once when `X` is pressed; once more when `y` confirms |
| Remove gate | `total() == 0` → confirmation; `total() ≥ 1` → refusal notice M-REFUSE with `N = total()` |
| Re-check at `y` | If `total()` became ≥ 1 between `X` and `y`, the removal is refused with M-REFUSE instead |
| Test fakes | Tests implement `SessionCounts` (for example a `HashMap<ProjectId, StatusCounts>`); the fake reporting 3 Working sessions drives US3 scenario 4 and the header snapshots with non-zero counts |

## Pluralization in M-REFUSE

| `N` | Text |
|---|---|
| 1 | `1 session` |
| ≥ 2 | `<N> sessions` |
