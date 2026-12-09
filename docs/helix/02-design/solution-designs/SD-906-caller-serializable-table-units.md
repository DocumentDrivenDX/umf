---
ddx:
  id: SD-906
  type: solution-design
  activity: design
  authoring:
    home: repo
  links:
    - id: US-906
      kind: informed_by
    - id: CONTRACT-906
      kind: informed_by
---

# SD-906: Native caller serializable table units

## Scope

[[US-906-caller-serializable-table-units]]; CONTRACT-081 and CONTRACT-906.

## Requirements Mapping

| Requirement | Component | Proof |
| --- | --- | --- |
| US-906-AC1 | Original caller session and native operations | STP-906 serial-order and privilege cases |
| US-906-AC2 | Pre-snapshot native fence and current admission | STP-906 lifecycle/authority interleavings |
| US-906-AC3 | Original savepoints, caller commit and outcome observation | STP-906 rollback/unknown-commit cases |

## Solution Approaches

Select explicit trusted caller isolation with original native pre-snapshot fence.
READ COMMITTED re-reading leaves a change window; extra source write privileges
and copied SQL guards violate the consuming invariant. Original UMF remains owner.

## System Decomposition

UMF owns caller_table_unit_fence, SessionPolicy isolation, original runtime native
admission and receipt/recovery behavior. The host owns outer BEGIN/mode/COMMIT and
bounded connection/process lifetime. App owns its exact source/approval/business
operation and independent expected state. TD-906 specifies the native changes.

## Constraints and Assumptions

Only fresh fabricated PG18 resources are selected for proof. Native lifecycle and
current-authority safety require actual experiments, not a loosened guard.

## Testing

STP-906 qualifies the source-built candidate and installed consumer. Published
support is not inferred from new source or passing default-isolation tests.


## Domain Model

Feature scope: caller-owned native table units under US-906. The unit binds an
original source bundle/reference inventory, opaque native fence, ordinary person,
caller transaction and original operation outcome. Business records remain owned
by their original model. Artifact: `SD-906-caller-serializable-table-units.md`.

## Traceability

US-906-AC1 maps to the original source inventory and native serializable operations;
US-906-AC2 maps to fence/current admission; US-906-AC3 maps to caller settlement and
same-key native outcome observation. TD-906 and STP-906 retain those allocations.
