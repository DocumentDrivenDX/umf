---
ddx:
  id: STP-906
  type: story-test-plan
  activity: test
  authoring:
    home: repo
  links:
    - id: CONTRACT-906
      kind: informed_by
    - id: TD-906
      kind: informed_by
---

# STP-906: Native caller serializable unit qualification

## Story Reference

[[US-906-caller-serializable-table-units]];
[[TD-906-caller-serializable-table-units]]; CONTRACT-906; original CONTRACT-081 native table lifecycle and outcome
semantics. The consuming reconciliation journey keeps its own independent oracle.

## Scope and Objective

Qualify the exact original source-built candidate on PostgreSQL18, not a patched
wheel or a model double. Record base source commit, diff/source and wheel digests,
codegen/driver/PG18 cohort and current native observation authority.

## Acceptance Criteria Test Mapping

| AC ID / Case | Observable assertion |
| --- | --- |
| Default compatibility | Existing READ COMMITTED callers retain behavior; adapter-owned SERIALIZABLE opt-in refuses |
| US-906-AC1 / Native unit positive | Ordinary caller reads independent A/B revisions and conditionally repairs target in one SERIALIZABLE outer transaction; original result pending until caller commit |
| Source rights | Source B remains SELECT-only and no UPDATE/MAINTAIN/owner/admin fallback is introduced |
| Drift before comparison | Either changed approved source revision refuses with no repair |
| Concurrent source edit | Controlled A/B interleavings yield one valid serial order or confirmed40001 with no partial repair; no stale approval accepted at comparison point |
| Write conflicts | Concurrent target repairs cannot both overwrite the same expected revision |
| Catalog fence | Head/revision/schema movement before snapshot, during shared-lock acquisition and after admission either blocks safely or refuses; no stale falsely current admission |
| US-906-AC2 / Current authority | Revocation and native role/grant changes at admission/use/commit boundaries retain original current-authority contract; no snapshot-hidden escalation |
| Rollback/cancel | Operation savepoint and outer rollback/cancel leave no business/outcome effect and drain borrowed connections |
| US-906-AC3 / Unknown commit | Lost outer COMMIT response preserves uncertainty; fresh current-authenticated same-key observation yields original committed/no-effect state, never a second write |
| Exact identity | Changed inputs under occupied key conflict; isolation profile cannot mint a fresh reservation slot |
| Installed candidate | Clean environment imports original candidate wheel, source/RECORD hashes and untouched generated model identity agree |

## Data and Setup

Use new fabricated PG18 resources, distinct ordinary people and independently
changing source rows. Use event-controlled native concurrency, bounded deadlines
and independent post-transaction observations. No production data or migrations.

## Failure Modes

Missing native mode/custody/authority proof is unavailable, never passed by skip,
mock, weakened expected state or read-then-write READ COMMITTED substitution.

## Build Handoff

Luna implements upstream runtime only in isolated original public source and
records exact candidate provenance. The consumer then locks that candidate and
proves its complete approval/repair/native worker journey without new privileges.


## Executable Proof

Implement cases in `python/umf_access/tests/native/test_caller_serializable.py`
in the isolated original release source working copy, using its existing native
PG18 test lane and original generated fixture model. The exact new source path
is planned, not claimed to exist. Run the release's `pytest -m native` selection
and a clean installed candidate consumer; record exact commands and actual results
before qualification. Existing default-isolation assertions remain required.
