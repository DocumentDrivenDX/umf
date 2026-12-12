---
ddx:
  id: FEAT-007
  type: feature-specification
  activity: frame
  status: draft
  authoring:
    home: repo
  links:
    - id: umf.prd
      kind: informed_by
    - id: umf.cross-cutting-requirements
      kind: informed_by
    - id: FEAT-005
      kind: informed_by
    - id: FEAT-006
      kind: informed_by
---

# FEAT-007: Field migration planning and backend execution

**Priority:** Current-source field migration planning proceeds under the
2026-10-21 owner direction. Offline composition and cross-document comparison
are not selected product slices.
**Covered PRD Subsystem(s)**: Evolution
**Covered PRD Requirements**: FR-18, FR-41
**Cross-Subsystem Rationale**: Field changes need explicit source identity,
dependency analysis and backend-qualified plans. NFR-4–6, NFR-10–11,
NFR-20–21, and NFR-50 also apply. **Stories:** US-051 (field migration only).

## Overview

UMF describes field migration intent against an exact current source and reports
backend-qualified plans, checks and recovery limits. A migration plan does not
resolve references across documents or establish data acceptance by itself.

## Problem Statement

The current core document model has no revision identity or package resolver;
core references are document-local. Field migration therefore operates on one
current source document and records exact source bytes separately from core
revision metadata. Physical execution and data acceptance remain host-owned.

## Field migration requirements

Owner direction, 2026-10-21, extends FR-18 planning to the complete field-change
lifecycle. These requirements govern [SD-007](../../02-design/solution-designs/SD-007-schema-migrations.md)
and the migration build plan.

- COMP-06: Describe additions, optional-to-required changes, removals and type
  changes using stable identities and exact before/after sources. Retain unknown
  content and report unresolved dependency meaning.
- COMP-07: Distinguish logical default resolution, future-write defaults and
  historical backfill. Required additions and tightening require evidence that
  all existing and concurrent writes satisfy the target before activation.
- COMP-08: Require explicit conversions, invalid-value policy and loss decisions
  for type changes. Native cast availability alone does not establish preservation.
- COMP-09: Separate logical retirement, physical deletion and retained-history
  policy. Resolve affected keys, relationships, queries, actions and security
  dependencies; never infer a destructive cascade.
- COMP-10: Produce deterministic, versioned plans and verifiable outcomes with
  backend capabilities, preconditions, approval scope and recovery behavior.
  Hosts execute scans, transformations and physical operations. Metadata alone
  cannot grant execution authority or establish complete data acceptance.
- COMP-11: Support atomic execution where qualified and resumable staged
  execution where required. Explicitly describe concurrent-write protection,
  client cutover, irreversible steps and recovery after uncertain outcomes.

## Success Criteria

US-051-AC11–16 define field migration outcomes against exact current-source
inputs, with portable planning parity and separate native execution evidence.
SD-007 and CONTRACT-081 govern the current table profile. Cross-document
resolution and comparison are not supported; unresolved external schema
dependencies block consumers that require them. Backend rollout beyond
PostgreSQL remains open.
