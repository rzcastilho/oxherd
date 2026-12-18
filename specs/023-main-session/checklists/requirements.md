# Specification Quality Checklist: Main Session — An Always-On Agent That Manages the Others

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-12-18
**Feature**: [spec.md](../spec.md)

## Content Quality

- [x] No implementation details (languages, frameworks, APIs)
- [x] Focused on user value and business needs
- [x] Written for non-technical stakeholders
- [x] All mandatory sections completed

## Requirement Completeness

- [x] No [NEEDS CLARIFICATION] markers remain
- [x] Requirements are testable and unambiguous
- [x] Success criteria are measurable
- [x] Success criteria are technology-agnostic (no implementation details)
- [x] All acceptance scenarios are defined
- [x] Edge cases are identified
- [x] Scope is clearly bounded
- [x] Dependencies and assumptions identified

## Feature Readiness

- [x] All functional requirements have clear acceptance criteria
- [x] User scenarios cover primary flows
- [x] Feature meets measurable outcomes defined in Success Criteria
- [x] No implementation details leak into specification

## Notes

- Validated in 1 iteration; all items pass.
- The file names `CLAUDE.md`, `AGENTS.md`, `POLICY.md`, `LEARNINGS.md`, the `oxherd ctl` commands, the handle `oxherd-main`, and the setting name `main_session` come from the source feature file and `main-session.md` as binding constraints (the tools read those names; the commands are the user-facing interface). They are requirements, not design choices, so they stay in the spec.
- The three open questions of the source are settled in C-6, C-14, and C-16 with the conservative option and recorded in A-3; none blocks planning.
- A-4: `send` is left off the permission lists (the tool's default asks). The source names only read commands, `spawn`, and `stop`; the plan may relax this.
- A-2: the product-spec amendment (agent-to-agent orchestration is out of scope there) is a release dependency, not a blocker, as in 021 and 022.
- The numeric state-format version (14 to 15) and the permission-list file path are plan details (A-11).
