---
ddx:
  id: US-051
  type: user-stories
  activity: frame
  status: draft
  authoring:
    home: repo
  links:
    - id: FEAT-007
      kind: informed_by
    - id: umf.prd
      kind: informed_by
    - id: US-044
      kind: informed_by
    - id: US-045
      kind: informed_by
---

# US-051: Plan and qualify field migrations for user schemas

**Feature**: FEAT-007

## Story

**As a** schema maintainer, **I want** a source-anchored field migration plan,
**So that** I can review required data checks, conversions, dependencies, and
recovery before a qualified host changes a deployed schema.

## Context

This story covers the 2026-10-21 current-source field-migration direction only.
Planning uses one source document and an exact target intent. UMF does not offer
revision-pinned cross-document resolution or a general read-only comparison of
two schema documents. A migration plan does not establish native compatibility
or row acceptance; hosts own scans, execution, and recovery.

## Field migration acceptance

The following outcomes are detailed in [SD-007](../../02-design/solution-designs/SD-007-schema-migrations.md).

- **US-051-AC11:** Given `Person(name)` and an added optional `birthday: date`,
  planning identifies the new stable Field, its physical absence binding and
  existing-row behavior; unsupported backends retain the complete blocked intent.
- **US-051-AC12:** Given an added required birthday or optional-to-required
  change, a literal or explicit backfill can satisfy existing rows only after
  complete target validation and protection against concurrent violations.
  A future-write default alone never discharges the historical-data obligation.
- **US-051-AC13:** Given a removed birthday, planning reports dependent schema,
  bindings, clients, operations and policies, requires explicit disposition,
  and distinguishes retirement, retained values and approved physical purge.
- **US-051-AC14:** Given a birthday type change, planning requires a qualified
  preservation rule or explicit conversion, validates target constraints, and
  refuses unapproved rounding, truncation, timezone inference or rejected rows.
- **US-051-AC15:** Given drift, stale approval, concurrent writes/migrators,
  cancellation or a lost commit response, the host prevents premature activation
  and can determine the recorded state or report an unknown outcome; resume
  cannot repeat non-idempotent work or invent data rollback.
- **US-051-AC16:** Given an atomic, staged or immutable-publication backend,
  the same intent produces a capability-qualified plan or explicit refusal.
  Bun/Chromium planning parity and native data-execution acceptance are separate.


## Edge Cases

Nullable and absent values remain distinct. Required additions, uniqueness
changes, and tighter constraints need a row-level check. Key removal may affect
references even when it relaxes uniqueness. Unknown semantics and extensions
remain unresolved; planning must not infer an open-world or closed-world record
policy.

## Dependencies

FEAT-007 COMP-06–11; FR-18; SD-007; CONTRACT-049 and CONTRACT-081. The current
table profile is single-document and backend-qualified. Cross-document
resolution and general schema comparison are outside current support.

## Out of Scope

Revision-pinned packages, cross-document reference resolution, standalone
read-only schema comparison, automatic data migration, native compatibility
inference, and implicit core revision fields.
