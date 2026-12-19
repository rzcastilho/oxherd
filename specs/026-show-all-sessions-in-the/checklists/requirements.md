# Specification Quality Checklist: All Sessions In The Bottom Bar, And Switching Between Them Without Detaching

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-12-19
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

- Iteration 1: all items pass.
- The Clarifications block names the "scripted session host" and the host's "key language" as the project's own test and platform vocabulary (same style as specs 016 and 023). No file, function, or crate is named in the requirements or the success criteria.
- Open risk, recorded in Assumptions and C-6: the default switch keys are not verified against Claude Code and Antigravity. The plan must check and record this. It is not a spec blocker.
- The mechanism of the switch is left to the plan (C-7); the spec fixes only the observable result.
- Iteration 2 (clarify): C-16 to C-24 added. The switch cycle now skips sessions that cannot take a live attach (feature 011). The edge case "the attached session exits" now matches 011 FR-019. The bar texts, Mono markers, hidden counts, fallback keys, stored ids, and refresh mechanism are exact. FR-023 was added. Code names in the Clarifications appear only as citations of sources. The requirements name the stored key ids, which are saved data, but no file or function. No `## NEEDS HUMAN` question remains. All items still pass.
