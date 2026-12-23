---
ddx:
  id: ADR-011
  type: adr
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: umf.prd
      kind: informed_by
---

# ADR-011: When a draft contract becomes accepted

**Status:** proposed, for the owner's decision. Nothing changes until the owner
accepts it.

## Problem

All 103 contracts are `status: draft`. No rule says when one becomes accepted, so
a draft contract, a shipped and tested one, and one that gives UMF a role it no
longer has all look alike.

## Decision

1. A contract becomes accepted, in a reviewed PR the owner approves, when:
   - it has no open items left;
   - it agrees with every accepted ADR; a contract that conflicts is amended first;
   - each normative rule names the fixtures that test it, and those fixtures pass
     in CI through every interface that exposes the operation. A rule without
     fixtures is marked untested, and the contract says so.
2. A contract whose subject UMF no longer owns becomes superseded, naming its
   successor or the host.
3. Contracts are promoted one PR each, shipped and tested ones first.
4. Documentation claims follow the contract's status.

## Why

- **Over promotion on design approval:** a contract describes behaviour; only
  passing fixtures show the behaviour exists.
- **Over one bulk promotion:** each contract needs its own check against the
  accepted ADRs and its own fixture list.

## Consequences

- Each promotion PR lists the contract's fixtures and their CI run.
- Contracts that describe execution in UMF are amended or superseded before any
  promotion.
