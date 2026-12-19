# Specification Quality Checklist: Release Binaries — Prebuilt oxherd Archives Attached to Each GitHub Release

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

- Release-contract names (tag pattern `v*`, target triples, archive name, `sha256sum` format) come from the seed issue and are user-visible, so they stay in the spec. Workflow file layout, action names, job structure and script locations are left to the plan.
- The two open questions of the seed are settled as assumptions (C-8 glibc only, C-9 no install script or Homebrew tap). Zero [NEEDS CLARIFICATION] markers.
- Constitution I: acceptance that needs a real tag push, GitHub upload, or arm64/macOS hardware is mapped to scripted checks in the container (C-15) and listed as out of autonomous scope for the plan.
- Clarify pass (2026-12-19): added C-17..C-27. It resolves a contradiction: the seed requires `oxherd --version` to run, but spec 021 makes `--version` print usage and exit 1. The fix adds that one argument shape (FR-019) and narrows FR-017. Guard semantics, dry-run scope, checksum line format, script and test placement, pre-release marking, concurrency, Intel macOS check, and document strings are recorded as defaults. No human escalation.
