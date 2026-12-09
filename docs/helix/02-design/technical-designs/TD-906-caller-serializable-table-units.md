---
ddx:
  id: TD-906
  type: technical-design
  activity: design
  authoring:
    home: repo
  links:
    - id: CONTRACT-906
      kind: informed_by
    - id: CONTRACT-081
      kind: informed_by
---

# TD-906: Original native caller serializable table units

## Scope

Implement CONTRACT-906 in original UMF access runtime against public release
umf-v0.5.8. Keep the current dirty Rust migration checkout untouched; Luna creates
an isolated managed public-source worktree when available. If the managed host
cannot attach that repository, use the owner-authorized exact public commit
source archive extracted outside consuming repositories, with full source digest
and no Git metadata/history; this remains upstream source, not vendored runtime. Batten consumes candidate wheels and
never copies the runtime or patches installed site-packages.

## Technical Approach

Trusted SessionPolicy adds transaction_isolation, default read_committed. SyncSession
caller ownership verifies actual mode and propagates it to head_session,
SyncNativeTableBinding and the original native lifecycle admission/write/outcome
programs. Trace every exact READ COMMITTED assertion reachable by the admitted
ordinary read/write/recovery subset in the released source. Administrative and
unrelated ingress profiles keep their restrictions. Any unsupported branch refuses.

Keep native SQL generation, RLS predicates, exact source/head comparison and
receipt codecs original. No conditional SQL is authored by Batten to replace a
native guard. Original source revisions are read independently under the same
serializable outer transaction; target write retains its own expected revision.

## Component Changes

The lifecycle shared lock must still protect admitted head/source custody.
Characterize snapshot acquisition before or during that lock: catalog movement,
DDL, native grant changes and revocation cannot produce a false current-admission
result. If current correspondence requires additional native fence observation,
UMF owns that fence and its qualification. Do not move privilege checks to an
admin transaction or broaden source rights. This is the decisive native proof,
not a reason to weaken the consumer invariant.

## Failure and Recovery

Original savepoints contain failed native calls. Preserve 40001 as confirmed
serialization rollback; preserve loss during outer COMMIT as unknown. Original
key recovery on a fresh current-authenticated transaction observes only the
original outcome and never applies again. No retry inside the session adapter.

## Implementation Sequence

1. Pin released source and reproduce the existing head-context refusal.
2. Add explicit trusted profile propagation and exact native guard checks.
3. Qualify STP-906 on fresh PG18 with actual ordinary read-only source grants.
4. Build candidate wheel and verify clean installed consumption with unchanged
   codegen a5 and original generated native model artifacts.
5. Run the consumer's two-source compare/approve/repair and drift/recovery journey.

## Testing

STP-906 owns native interleavings, lifecycle/authority changes and installed
candidate provenance. Consumer test budgets remain with their owner; no hidden
helper bodies or successful doubles replace the required native scenarios.

## Risks

The original READ COMMITTED restriction protects live admission; a broader mode
is not qualified by weakening a predicate. A missing current-head/authority fence
blocks candidate acceptance until UMF supplies and proves the original mechanism.


## Exact caller integration

Original public caller_table_unit_fence owns pre-snapshot lifecycle lock custody.
The consuming host broker enters it on the idle connection before BEGIN, sets
SERIALIZABLE before any statement snapshot, and keeps its returned fence with the
caller-owned SyncSession scope. Extend the broker only with an optional trusted
pre-BEGIN context factory selected by host registration. Existing callers are
unchanged. No application supplies native sources/SQL/factory or changes isolation.

First implement the Psycopg3 synchronous native profile used by the consumer.
Other adapters and administrative/ingress programs remain explicitly unsupported
for this new mode. The fence closes the lifecycle-lock snapshot gap; current ACL
and authority still require the exact native live checks and STP-906 interleavings.

Governing story [[US-906-caller-serializable-table-units]] and parent
[[SD-906-caller-serializable-table-units]] allocate US-906-AC1, US-906-AC2 and
US-906-AC3; STP-906 owns their exact native proof.
