# Specification Quality Checklist: Control Interface — Send Prompts, Start and Stop Sessions

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-12-17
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

- Validated in 1 iteration; all items pass. One wording fix during validation: "tmux" replaced by "the session host" in FR-019.
- The command names and options (`oxherd ctl send|spawn|stop`, `--tool`, `--no-isolation`, `--prompt`), "no socket, no new dependency", and the file-based channel come from the source feature file and feature 021 as binding constraints (user-facing interface and Constitution VI). They are requirements, not design choices.
- SC-009 names "a standard JSON parser" because the source requires a machine-readable document (A-1).
- Open questions of the source are settled as assumptions, not markers: acceptance-only `send` (C-6, A-3), product-spec amendment as a release dependency (A-2).
- C-18 / A-4: prompt text rests briefly in an owner-only request file. The plan MUST record this under Complexity Tracking.
- C-15: request limit for `send` and `spawn` is raised to 256 KiB because a 50,000-character prompt can exceed 64 KiB; the plan fixes the encoding contract.
- Codebase notes for `/speckit-plan` (not spec content): spawn and stop logic is inside `App` methods that change mode, selection, and notices, so the shared core must be extracted without those side effects (C-3, FR-021); the usage text, the control-request verb and failure enums, and the pinned CLI tests need extension.
