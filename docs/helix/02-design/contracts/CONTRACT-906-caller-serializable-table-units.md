---
ddx:
  id: CONTRACT-906
  type: contract
  activity: design
  authoring:
    home: repo
  links:
    - id: CONTRACT-081
      kind: informed_by
---

# CONTRACT-906: Caller-owned serializable table units

## Purpose

Allow one authenticated caller to read independent source revisions and apply a
native table repair at a serializable comparison point, without source UPDATE
privileges, an alternate ORM or application-owned SQL lowering.

## Scope and Boundaries

This is an upstream UMF candidate profile, not current published support.
Original source pin: `umf-v0.5.8`, SHA
`efb4042719866888ad80c01cb2da694972eb2738`, supplies access 0.1.0.dev8 and
codegen 0.1.0a5. Its lifecycle/head.py:172 requires READ COMMITTED and therefore
correctly refuses this caller profile. Row-original/native outcome custody also
contains isolation assertions. CONTRACT-081 remains the default profile.

Only original SyncSession/SyncNativeTableBinding ordinary declared reads,
conditional writes and original outcome observation are in scope. Native schema
apply, ingress, copy/archive and administrative lifecycle profiles remain READ
COMMITTED unless separately qualified. No public isolation selection comes from
model/document/input bytes.

## Normative Surface

Append trusted `SessionPolicy.transaction_isolation` with closed values
`read_committed` (default) and `serializable`. SERIALIZABLE is admitted only with
`SyncSession(..., transaction_owner="caller")` and a healthy already-active
PostgreSQL18 SERIALIZABLE outer transaction. The caller sets it before any query.
The runtime must verify the actual isolation, never SET it after snapshots exist,
change isolation mid-unit, commit the outer transaction or silently retry a unit.
Adapter-owned sessions preserve their existing default and refuse this opt-in.

Carry this trusted expectation through original head preparation/observation,
pre/post live admission, native row-original/write receipt and recovery checks.
Each guard must compare actual isolation against the exact selected profile;
replacing the global READ COMMITTED check with a permissive set is insufficient.
Direct public head calls may accept an explicit trusted expected-isolation keyword
with READ COMMITTED default. Missing propagation refuses before data effects.

A successful unit contains all source reads and guarded target repair in one
caller transaction, with original RLS/current-person/native model/outcome checks.
Savepoints isolate operation failure without releasing outer transaction locks.
Original native result remains pending-caller-commit until the owner confirms
COMMIT. Preserve original operation/key/input/source/outcome identity across
observation and profile selection; changing isolation must not create a second
reservation namespace or fresh write for an already occupied original key.

Confirmed SQLSTATE40001 is a rolled-back serialization conflict requiring a fresh
comparison and human approval of changed inputs. It is not an unknown commit.
A lost COMMIT acknowledgement remains uncertain and observes the original key on
a fresh authenticated transaction. No generic automatic apply retry is permitted.
Native driver errors must preserve this distinction through session cleanup.

## Lifecycle and Authority

Serializable snapshots can hide newer catalog or authority changes. Before data
admission, preserve the original lifecycle shared-lock/source-custody guarantees
and fail closed if the held snapshot cannot establish required current head and
privilege correspondence. Concurrent native schema/revision/grant/revocation must
be included in qualification; a string whitelist alone is not evidence. Preserve
person/batch separation and original session settings, row factories and borrowed
connection ownership on all savepoint/error/cancel paths.

Do not grant UPDATE/MAINTAIN to source readers for locking. PostgreSQL18 SELECT
FOR SHARE/KEY SHARE/UPDATE requires UPDATE on at least one column; strong table
locks require additional privileges and are not a substitute. Plain READ
COMMITTED re-reading after a write leaves another change window and does not
implement this profile. A valid serialization may order a concurrent source edit
after the repair; rejecting every edit until physical COMMIT is not required.

## Compatibility and Qualification

Implement only in an isolated original public-source working copy of the exact release, preserving unrelated active working files. Build original candidate
wheels under an unmistakable local candidate version, for example
`0.1.0.dev9+battenserializable1`, with base commit, diff/source digest, build inputs,
wheel hash and exact codegen/driver/PG18 cohort. This label is not a published
release claim. Update dependent source pins only after STP-906 native proof.
Unqualified candidates remain explicit unsupported; this is an implementation
handoff, not permission to omit the required consumer journey.

## Sources

[Original public release](https://github.com/DocumentDrivenDX/umf/releases/tag/umf-v0.5.8).
[PostgreSQL18 SELECT privileges](https://www.postgresql.org/docs/18/sql-select.html).
[PostgreSQL18 serializable semantics](https://www.postgresql.org/docs/18/transaction-iso.html).


## Pre-snapshot lifecycle fence

The candidate must not wait for a lifecycle lock under an already captured
SERIALIZABLE snapshot and then call old metadata current. Introduce original
host-only `caller_table_unit_fence(connection, sources, *, statement_timeout_ms,
lock_timeout_ms)` as a synchronous context manager over one idle ordinary
Psycopg3 connection. `sources` is the exact trusted bundle/reference tuple,
not caller SQL. It acquires original lifecycle shared session advisory locks in
deterministic schema order before the caller begins the SERIALIZABLE transaction,
and issues an opaque connection/process-bound fence handle. Metadata/data admission
still occurs inside the actual unit under original person/RLS checks. No owner
identity or new source DML privilege is needed to hold an advisory lock.

Append `SyncSession(..., transaction_owner="caller", caller_fence=fence)` for
this profile; `caller_fence` defaults null for existing callers. Its opaque native
handle has no public value/dictionary minting constructor. The caller-owned adapter
must require that fence for this profile, verify same
connection/process/source inventory and lock custody, then retain it until outer
COMMIT/ROLLBACK is confirmed. The native context manager releases only its own
session lock acquisitions after transaction end; cancellation/error drains the
physical work, rolls back or discards the connection before releasing custody.
A forgotten/open transaction or ambiguous physical cleanup discards the connection.
Preexisting locks are not guessed or unlocked. The implementation must refuse
unsupported pool/driver fence ownership rather than approximate it.

Batten's broker needs a trusted synchronous pre-BEGIN context factory on the
same worker/connection to enter this original native fence, then set SERIALIZABLE
before its first query. That factory is compiled provider registration, never an
app callback. Native shared/exclusive lifecycle maintenance must use the same
original lock identity. Qualification also tests direct native grant/revocation
because an advisory fence alone does not freeze independently administered ACLs.


## Precedence and Compatibility

CONTRACT-906 is an explicit opt-in extension to CONTRACT-081. Existing defaults,
wire models, native authority and original occupied-key behavior retain precedence
outside the new caller profile. Candidate acceptance is limited to qualified
ordinary Psycopg3 synchronous table operations.

## Error Semantics

| Condition | Required outcome |
| --- | --- |
| Missing/wrong fence or isolation | Refuse before effects |
| SQLSTATE40001 | Confirmed rollback; fresh comparison required |
| COMMIT acknowledgement lost | Original outcome uncertain; same-key observation |
| Current head/authority cannot be established | Refuse; no privilege fallback |

## Examples

The trusted caller enters original caller_table_unit_fence on an idle connection,
then BEGINs SERIALIZABLE and composes SyncSession with transaction_owner caller,
matching SessionPolicy isolation and returned caller_fence. Original A/B reads
and conditional target repair run in that transaction. The host validates the
native pending-caller-commit receipt, commits once and publishes success only
once COMMIT is known. A concurrent source edit may serialize after the repair;
a changed approved revision observed at comparison refuses.
