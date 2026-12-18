# Specification Quality Checklist: Events and Heartbeat — The Main Session Learns What Happens to the Others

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
- The message tags `[EVENT]` and `[HEARTBEAT]`, the cue prefix `NEED:`, the line format, and the setting names `main_events` and `heartbeat_minutes` come from the source feature file and `main-session.md` as binding constraints. They are the user-facing interface between the manager and the agent, so they stay in the spec.
- The two open questions of the source are settled in C-11 (cue for Claude Code only) and C-12 (three statuses, one setting for all events) with the conservative option and recorded in A-3; none blocks planning.
- Known limits recorded, not defects: text left in the main session's prompt box after a detach (A-5), a reused main session keeping the old instruction files until its agent restarts (C-13), no cue for Antigravity (C-11).
- Plan details left open on purpose: wording of heartbeat item lines, duration unit, how a message is submitted to each tool, and whether the settings change the state version (A-7, A-8).
