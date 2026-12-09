---
ddx:
  id: US-906
  type: user-stories
  activity: frame
  authoring:
    home: repo
---

# US-906: Compare and repair through one native caller transaction

## Story

**As a** host integrating original native tables
**I want** independent source reads and a guarded repair at one serializable point
**So that** source drift cannot invalidate an approved repair without detection.

## Context

The owner authorized this upstream extension for a consuming reconciliation
journey. Source readers must retain their existing privileges; original UMF owns
native admission, SQL lowering, lifecycle fencing and outcome custody.

## Acceptance Criteria

- **US-906-AC1** — Given independently changing approved source revisions, when a qualified caller unit repairs its target, then the result has a valid serial comparison point, original identity and no extra source privileges.
- **US-906-AC2** — Given catalog or current authority changes, when the unit acquires custody or executes, then original native checks remain current or refuse before unauthorized effects.
- **US-906-AC3** — Given serialization failure, cancellation or lost commit acknowledgement, when the caller settles or observes original work, then confirmed rollback and original uncertainty remain distinct with no blind new write.

## Dependencies

CONTRACT-081 and candidate CONTRACT-906. PostgreSQL18 and exact original
source-built runtime/driver/model cohort qualification precede consumer adoption.

## Out of Scope

Administrative schema/ingress profiles and additional driver isolation profiles
retain their own qualification; no alternate ORM or copied engine is introduced.


## Walkthrough

1. Host acquires original native lifecycle fence before a transaction snapshot.
2. Host begins SERIALIZABLE and binds the original caller session.
3. Native source revisions are compared and target repair is conditionally applied.
4. Host commits once or observes the original uncertain key after interruption.

## Edge Cases

Wrong fence, stale head, changed privilege and malformed source refuse. Concurrent
source edits must fit a valid serial order or abort the unit; no new privileges.

## Test Scenarios

| AC ID | Scenario | Expected |
| --- | --- | --- |
| US-906-AC1 | Two-source comparison and repair | Valid serial point and original receipt |
| US-906-AC2 | Head movement or revocation | Current native refusal or safe blocking |
| US-906-AC3 | Serialization or lost commit | Rollback versus original uncertainty preserved |
