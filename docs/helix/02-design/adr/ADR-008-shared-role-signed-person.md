---
ddx:
  id: ADR-008
  type: adr
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: CONTRACT-079
      kind: informed_by
    - id: CONTRACT-081
      kind: informed_by
    - id: SPIKE-010
      kind: informed_by
    - id: TD-056
      kind: informed_by
---

# ADR-008: One shared database role with a signed person

**Status:** paused by the owner on 2026-12-18. Slice 1 of
[SD-034](../solution-designs/SD-034-shared-role-signed-person.md) is merged: the
signer, the fixed examples and the verifying functions, used by nothing. Slices 2
onward are not built, and nothing in UMF's behaviour for installations changes.
For now an operator adds each person with one small command on the host side, and
the owner is not convinced the signed-value design is worth its complexity. Work
starts again only when the owner says so.

## Problem

UMF decides who sees a row by the PostgreSQL role in effect. A *role* is
PostgreSQL's word for an account. Today each person needs their own, created
before they first arrive. A host that admits people by their group in an
identity store meets people it has never seen. They have no role, so every call
fails. (The *host* is the server process that signs people in and calls UMF.)

The owner decided to move access to tables from individuals to roles. That move is
paused; see the status above.

## Decision

1. One runtime role serves many people. People do not get database accounts.
2. The host states the person, their in-app roles and their groups for each
   transaction, and signs that statement.
3. Row rules verify the signature before they use the statement, and treat a
   missing, changed, expired or reused statement as no access. UMF's session checks
   it before every operation and reports a bad one as an error.
4. A PostgreSQL setting carries the signed statement. The setting itself proves
   nothing.
5. The person is still recorded, as the owner of a row and in saved results.
6. The per-person role model stays supported and its output does not change.

[SD-034](../solution-designs/SD-034-shared-role-signed-person.md) explains the
design. [CONTRACT-087](../contracts/CONTRACT-087-signed-identity.md) holds the
proposed exact rules.

## Why not something smaller

| Alternative | Why not |
| --- | --- |
| A plain setting with the person's name | Any SQL on the connection can change it. UMF's documents refuse it, and they are right |
| A table that only a special function may write | It needs a write, and UMF reads in read-only transactions |
| Create a database role at first sign-in | It works without a UMF change, but the running host can then create permanent accounts for any name. It is the fallback if this decision is rejected |

## Consequences

- The database no longer tells people apart by itself. It relies on the host's
  signature.
- Code in the host process that can read the signing key can sign as anyone.
- Other SQL on the connection can no longer become another person. Today it can.
- UMF gains a key to install, protect and rotate.
- Two identity models must be tested for as long as both are supported.
