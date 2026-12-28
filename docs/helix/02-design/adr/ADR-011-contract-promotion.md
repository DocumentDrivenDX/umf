---
ddx:
  id: ADR-011
  type: adr
  activity: design
  status: accepted
  authoring:
    home: repo
  links:
    - id: umf.prd
      kind: informed_by
    - id: ADR-010
      kind: informed_by
    - id: CONTRACT-072
      kind: references
    - id: CONTRACT-079
      kind: references
    - id: CONTRACT-081
      kind: references
---

# ADR-011: When a draft contract becomes accepted

**Status:** accepted by the owner on 2026-12-24. Rules 5 to 9 record the owner's
answers.

## Problem

On 2026-12-24, 103 contracts had `status: draft` in their front matter. Nine files in
`docs/helix/02-design/contracts/` had no status field:

- seven redirect stubs for identities that moved: CONTRACT-050, 051, 052, 053, 056,
  057 and 062 (each name also belongs to a live contract);
- CONTRACT-061, which has front matter but no status;
- `security-association-binding.proposal.md`, a proposal, not a contract.

Two live contracts shared the identity CONTRACT-083.

No rule says when a contract becomes accepted. A draft, a contract that is shipped
and tested, and one that gives UMF a role ADR-010 took away all look alike.

## Decision

1. **Statuses.** A contract's front matter `status` is one of:

   | Status | Meaning |
   | --- | --- |
   | `draft` | Written, not accepted |
   | `accepted` | Passed the checklist in rule 2 |
   | `superseded` (new) | UMF no longer owns the subject, or another contract replaced it |

   Redirect stubs and proposals are not contracts and carry no status.
2. **Checklist for `accepted`.** A contract becomes accepted, in a reviewed PR
   approved as rule 5 says, when:
   - it has no open items left;
   - it agrees with every ADR the owner has decided, ADR-010 included, whatever
     that ADR's own front matter says. A contract that conflicts is amended or
     superseded first;
   - every normative rule carries a fixture reference (rule 3), and the evidence in
     rule 6 passes.
3. **Fixture references.** Directly under each normative rule, one line in this
   form:

   ```text
   Fixtures: fixtures/<path>.json, fixtures/<path>.json
   ```

   It names files in the shared fixture corpus of ADR-010 decision 4, which the
   generic loops `crates/umf-core-wire/tests/fixtures_corpus.rs`,
   `python/tests/test_fixtures_corpus.py` and `tests/fixtures-corpus.test.ts` run.
   A rule without such fixtures carries `Fixtures: untested` instead. That line is
   the `untested` marker.
4. **Superseded contracts.** The first line under the title names the successor
   contract, or says that the host owns the subject. The front matter links the
   successor with `kind: references`.
5. **Who accepts.** The owner approves each acceptance, for now.
6. **Evidence.** The fixtures a contract names pass in CI through the generic loop
   of each interface that exposes the operation. Where the contract is about
   database behaviour, the database gate runs ADR-010 decision 4 names pass too.
7. **Untested rules.** In the first batch, no contract is accepted with any
   `Fixtures: untested` line. Later contracts may be accepted with such lines, and
   the marker is shown wherever the contract is cited as accepted.
8. **First batch.** A pilot of three to five contracts that are already shipped and
   tested. The owner picks them from a proposed list. Their existing tests count
   only once they are moved into the shared fixture corpus.
9. **Cleanup first.** Before any acceptance, one separate PR removes the redirect
   stubs whose numbers belong to live contracts, renumbers duplicate identities,
   and gives every remaining contract a status. A stub that code still names stays,
   without a status, until that code points at the live contract.
10. **Manual review.** No script or CI check reads the status field or the fixture
    references today. Each acceptance is a manual review against rule 2. A CI check
    that reads statuses and `Fixtures:` lines is later work.
11. **Documentation.** Documentation may call a contract accepted or tested only
    when its status says so.

## Why

- **Over promotion on design approval:** a contract describes behaviour; only
  passing fixtures show the behaviour exists.
- **Over a per-binding test suite:** ADR-010 already gives one format, one
  comparison in the core and one loop per interface.

## Consequences

- Each acceptance PR lists the contract's fixtures and their CI run.
