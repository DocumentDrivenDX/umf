---
ddx:
  id: SD-040
  type: solution-design
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: ADR-010
      kind: informed_by
    - id: DB-001
      kind: informed_by
    - id: CONTRACT-081
      kind: references
    - id: SD-035
      kind: references
    - id: SD-037
      kind: references
    - id: SD-039
      kind: references
    - id: SD-911
      kind: references
---

# SD-040: Hosts serve tables from results an operator prepared

**Status:** draft. Design only; nothing here is built. It has no open owner
question: the one question it raised was decided on 2026-12-25 (section 8).

A host that serves declared tables today does authoring work at run time. It
recompiles the deployment bundle through `umf-codegen`, lowers each operation
through `umf-weft`, and inspects the table lifecycle in the core for read sets.
This design moves that work to the operator profile. The host admits and binds
the prepared results with `umf-core` and nothing else. UMF's pure-function rule
is decided in [ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md).
This design follows that rule and adds only what is specific to prepared tables.

## 1. The problem, with evidence

### 1.1 What the host does at run time today

- **It imports `umf-codegen` at start.**
  - `observe_table_head(_async)`
    (`python/umf_access/src/umf_access/unified/head_session.py:87,99`) calls
    `_prepare`. From there the path runs through `prepare_table_head`
    (`lifecycle/head.py:103`) to `_original_source`, which runs
    `from umf_codegen import verify_table_deployment` (`head.py:121`).
  - That verifier (`crates/umf-codegen/src/deployment/mod.rs:97-200`) recompiles
    the whole UMF source in the bundle, with and without rounding columns. It then
    checks that the canonical JSON equals the bundle.
  - The table reader (`unified/table_reads.py:100`), prepared writes and the
    correspondence check reach the same path.
- **It imports `umf-weft` on the first call to each operation.**
  - `_TableReader._prepared_for` (`unified/table_reads.py:121-141`) builds one Weft
    module per reader. It prepares each operation once and caches the result until
    the session policy changes.
  - Each request then calls Weft's `bind_json` with the call.
  - `_TableWriter` (`unified/table_writes.py:83`) shares the cache.
- **It compiles for read sets on every call.** The read-set work (SD-037, PR 393)
  does two things per call:
  - `readSets/admit` runs `umf_codegen::CodegenEngine::inspect_table_lifecycle` over
    the source inside the core (`crates/umf-core-wire/src/read_sets_binding.rs`,
    PR 393 head `b47720b2`).
  - SD-037 lowers each read set through Weft (`lowerReadSet`).

Neither package is declared by `umf-access` (`python/umf_access/pyproject.toml:12`).

### 1.2 What this means for the App

batten ADR-025 locks the App (`databricks-apps`) with neither package. Only the
operator profile (`databricks-operator`) holds them. Under that lock, a locked App
could not serve tables at all.

On 2026-12-24 the owner decided two things:

- add both packages to the App lock now (batten PR 296, still open; B3 assumes it
  merged and drops out if it does not);
- remove them when this design is built.

The gain of this design is an App that serves tables with nothing added to its
lock.

### 1.3 What the run time actually needs

- **The head check** reads `configuration`, `expectedCatalog`, `source.utf8` and the
  three digests. It compares them with the installation reference and with the
  `umf_lifecycle_head` row. It never uses the DDL `steps`.
- **Recompiling** proves only that the bundle comes from its source. The operator
  already proves that when it compiles and verifies the migration that writes the
  head row.
- **Operation lowering** depends on declaration-time data, with one exception: the
  requested read size (section 2.3).

Two paths already run without authoring packages, and this design follows their
trust model:

- **Prepared migrations.** `umf.prepared-table-migrations/2` (`lifecycle/prepared.py`)
  is admitted against a trusted digest. CI proves the migration runtime installs
  with no authoring package (`.github/workflows/ci.yml:443-455`).
- **The generated fixed-query path.** `umf-access-generated-executor` binds without
  Weft, but it is a separate distribution and covers fixed queries only.

## 2. What "prepared" means

### 2.1 One artifact per database: `umf.prepared-tables/1`

ADR-025 decision 6 makes `tables-prepare` per database, so the artifact is per
database too. The operator profile writes it at `tables-prepare`, using an
authoring function in `umf-access`'s build layer (slice U3). That function needs
`umf-codegen` and `umf-weft`.

| Member | Content |
| --- | --- |
| `version` | `"umf.prepared-tables/1"` |
| `target` | `{"profile": "postgresql18" \| "lakebase18", "major": 18}` |
| `issuer` | `{"umfVersion", "weftVersion", "codegenResourceDigest"}`, kept for diagnosis and never compared |
| `operationProfile` | the table-operation module profile, for example `weft.table-operation-module/0.2` |
| `modules` | one member per module deployed to the database, keyed by module id (below) |
| `artifactDigest` | SHA-256 over the RFC 8785 canonical JSON of every other member |

Each member of `modules` has these parts:

| Member | Content |
| --- | --- |
| `deployment` | the bundle returned by `verify_table_deployment` (`umf.table-deployment/0.1` or `/0.2`), unchanged, with its `bundleDigest` |
| `binding` | the native binding the reader uses today: `modelJson`, `modelSha256`, `schema`, `nativeLifecycle` |
| `lifecycle` | the result of `inspect_table_lifecycle` over the source, which `readSets/admit` computes per call today |
| `operations` | one entry for every declared operation (section 2.3) |
| `readSets` | one entry for every declared read set (section 2.4) |

The artifact is all or nothing. If Weft refuses any declared operation or read
set, or any deployment fails verification, the operator gets no artifact, and the
refusal names the module and the item.

### 2.2 The head evidence: a verified bundle in place of a recompiled one

At prepare time the operator runs `verify_table_deployment` and stores the bundle
it returns. At run time the core checks, with no compiler, for every module:

1. `deployment.bundleDigest` equals the hash of the bundle body, the same
   `hash_value` as `deployment/mod.rs:1820`.
2. `sourceDigest` equals the SHA-256 of `source.utf8`, and `configurationDigest`
   equals the hash of `configuration`.
3. The binding agrees with the bundle. This is the check `table_reads.py:96-104`
   makes today, moved into the core.

The core then returns the bundle that `_original_source` returns today.
`_checked_reference`, the head steps and correspondence are unchanged. Moving them
into Rust is the last row of ADR-010's retirement table.

### 2.3 Operation entries, and what Weft writes into SQL text

These facts come from Weft v0.4.59 (`5915ba4f`), the version batten ADR-025 locks.
Slice W0 (PR 416, in review) runs `bind_json` and `bind_connection_json` over the
corpus. It compares the three SQL members `dbapiSql`, `sql` and
`nativeDescriptionSql`. Its findings so far are folded in below.

- **Request values are parameter slots.** Inputs and cursor positions lower to
  parameter sources (`weft-postgresql/src/table_operation.rs:421` for
  `{"kind":"after"}`). The presence of `after` changes the predicate, so it is
  part of the call shape. In the SQL members PR 416 compares, W0 found no input
  value, `after` value or previous probe.
- **The requested read size is written into the SQL text.**
  - For `read` operations with result `many` or `page`, `PreparedOperation::bind`
    sets `max_rows` to the requested size (`weft-core/src/table_operation.rs:177`).
  - Lowering writes `LIMIT {max_rows + 1}` (`weft-postgresql/src/table_operation.rs:506`,
    with the value at 513).
  - `bind_connection_json` binds size 0 as size 1 to pass admission, then lowers
    with a connection size of 0. The text is therefore `LIMIT 1`, the lookahead
    row alone, not `LIMIT 0` (`table_operation.rs:769`). On the connection path
    the SQL members W0 compares depend on size only through `LIMIT`.
  - `result.maxRows` in the program carries the same number.
- **The write bound guard writes `count(*) <= {max_rows}` into the text**
  (`table_operation.rs:691`). For writes, `max_rows` is always the declared maximum,
  so this text is fixed per operation and needs no parameter.
- **The batch-insert matrix program writes the item count into the text.**
  - `insert_batch::compile` sends item values as one `jsonb` matrix parameter
    (`table_operation/insert_batch.rs:83`).
  - Its guard writes `effects <= {items.len()}` (`insert_batch.rs:279-284`, still
    present in 0.4.63), so the text changes with the number of items.
  - The per-item program, used when the insert scope does not qualify
    (`insert_batch.rs:94`), has no count in its text.
  - The matrix program also falls back to the per-item program when
    `matrix_size` exceeds 8 MiB (`insert_batch.rs:127`). `matrix_size`
    (`insert_batch.rs:45-78`) counts the converted native values plus the
    literals, not the invocation bytes. So `bind_json`'s 4 MiB invocation cap
    does not by itself make the fallback unreachable, and W0 did not exercise
    it.

So the call shapes plus parameters cannot express a read whose size is requested,
or a matrix batch insert.
One program per (shape, size) up to the declared maximum would make the artifact
too large, and so would one program per item count. **Slice W1 is required.**
It makes two changes:

- Weft emits the read limit as a bind parameter. The parameter source
  `{"kind":"limit"}` holds size plus one, which gives 1 for size 0 on the
  connection path.
- Weft emits the matrix guard's item count as a bind parameter
  (`{"kind":"itemCount"}`), or reworks the guard so that its text does not
  depend on the count. Comparing against `pg_catalog.jsonb_array_length` of the
  matrix parameter the program already has needs no new parameter source.
- Weft refuses a matrix whose `matrix_size` exceeds 8 MiB instead of switching
  to the per-item program. The export states the bound so the core refuses the
  same calls (section 4). This follows the rule below: a call that one prepared
  text cannot serve is refused, not lowered differently.

The settled rule is this: an operation Weft cannot express as a finite set of
call shapes with every request value in a parameter is refused at prepare time.
The run time never lowers.

Each operation entry has these members:

| Member | Content |
| --- | --- |
| `kind` | `query`, `read` or `write`, taken from `body.kind` |
| `declaration` | the `umf.table-operation/0.1` declaration, verbatim |
| `shapes` | one program for each call shape the declaration admits |
| `entryDigest` | SHA-256 over the canonical entry without this member |

The call shapes are:

- one shape for a fixed query;
- for ordinary reads and writes, at most `single`, `single+after`, `batch` and
  `batch+after`;
- for batch inserts, the matrix program when the insert scope qualifies, and the
  per-item program otherwise. Because W1 makes the 8 MiB overflow a refusal, the
  choice is fixed for each operation by construction, and the entry carries one
  batch program.

Each program holds:

- `dbapiSql` and `nativeDescriptionSql`;
- `dbapiParameterOrder`, `parameterSources` and `outputs`;
- `result` with its guards, plus `obligations`, `transport`, `version` and
  `programDigest`.

Fixed queries reuse the existing export (`export_generated_program_json`, checked by
`build/generated_native.py:696-740`).

### 2.4 Read-set entries

A read-set entry holds:

- the read-set declaration;
- each node's lowered program, in the form of section 2.3;
- the source digest that SD-037 uses as its `schema`.

`readSets/admit` takes the admitted module (its `lifecycle` and the read-set entry)
instead of the source, and lowering moves from the call to `tables-prepare`. This
is not an owner question. ADR-010 decisions 1 and 6 (Weft lowers; one path) and
ADR-025's rule that the App lock gains nothing already decide it. The change
lands before SD-037's slices reach a host (slice U5).

### 2.5 Storage, pinning, versioning and revision

- **Storage and pin.** The artifact goes in the prepared deployment folder. Its
  path and `artifactDigest` are recorded inside `application.umf.json`, which the
  approved environment digest already pins (batten ADR-024). A digest shipped
  beside the artifact in App configuration would only attest itself.
- **No database change.** The head row already binds `bundle_digest`.
- **Versioning.**
  - The artifact version is `umf.prepared-tables/1`, with its JSON Schema in
    `spec/`.
  - A new member or shape needs a new major version.
  - `admit` checks the artifact version, the operation profile and every program
    `version` (`weft.table-operation/0.1`). Version skew therefore fails at start,
    not on the first call.
- **Revision.** The deployed table revision of each module is its `bundleDigest`.
  - A Weft upgrade with the same bundles gives a new `artifactDigest` with the same
    revisions, and the operator re-pins it.

### 2.6 How the host knows it has the right artifact

At start, and whenever it re-reads the head, the host makes four checks:

1. The digest pinned in `application.umf.json` admits the artifact
   (sections 2.2 and 2.5).
2. Each module's three digests equal those in that module's installation
   reference.
3. The head row's digests equal the reference. The existing head steps check this.
4. The session policy's operation profile and target equal the artifact's.

A mismatch at check 2 or 3 means the artifact is stale (section 4).

## 3. The run-time interface

### 3.1 Pure functions in the core

All three are registered once in `umf_core_wire::execute_request` (ADR-010
decision 3). Each takes one JSON request and returns one JSON result. They have no
I/O, clock or state.

**`preparedTables/admit`**

- Request: `{"artifact": <UTF-8 JSON text>, "trustedDigest": <hex>, "expect": {"target", "operationProfile"}, "references": {<module>: <installation reference>}}`
- Result: for each module, `{"bundle", "binding", "lifecycle", "configuration", "bundleDigest", "sourceDigest", "configurationDigest", "operations": {<id>: {"kind", "entryDigest", "shapes"}}, "readSets": {<id>: {"entryDigest"}}}`, or a refusal (section 4).
- It takes text, so the digest covers exactly the bytes the host read. Duplicate
  members and non-finite numbers are refused the same way in every language.

**`preparedTables/bind`**

- Request: `{"entry": <one operation entry>, "entryDigest": <from admit's result>, "call": {"kind": "single" | "batch", "inputs" | "items", "size"?, "after"?}, "idempotencyKey"?}`
- What it does:
  1. Recomputes the entry digest and refuses if it differs, so a host-supplied
     entry is never trusted on its own.
  2. Picks the shape and admits each input against its declared UMF field type,
     using the core's own value admission (UMF type semantics, already in the core).
  3. Places the admitted values, the cursor position and the limit in
     `dbapiParameterOrder` and fills `nativeInputs` and `result.maxRows`.
- Native carrier conversion stays in Weft's SQL text: W1 casts every parameter in
  SQL, as `insert_batch` already does (`($n)::pg_catalog.numeric`). The core
  therefore holds no copy of Weft's per-carrier value logic.
- Result: `{"program", "parameters"}`, or a refusal.

**`readSets/admit`** (changed by U5) takes the admitted module and the read-set
entry, with its `entryDigest`, in place of the source. The other PR 393 operations
(`decode`, `decodeCursor`, `encodeCursor`, `failures/classify`) are unchanged.

The host keeps the admitted results in memory, as `_TableReader` keeps its caches
today. Cursor tokens, the cursor secret, the head steps and execution stay in the
host layer.

### 3.2 What `umf-access` changes (0.11.0)

- `observe_table_head(_async)`, the reader and writer factories, and
  `verify_table_correspondence` take `prepared_tables: bytes` and
  `trusted_digest: str` in place of `bundle` and `binding`.
- `_original_source` calls `preparedTables/admit`. Its `umf_codegen` import is
  deleted.
- `_prepared_for` calls `preparedTables/bind`. Its `weft` import and the module
  cache are deleted.
- The operator's `umf-table` commands keep their `umf_codegen` imports. These are
  `lifecycle/catalog.py:215`, `ledger.py`, `concurrent.py` and `cli.py`.

### 3.3 One code path

The local host uses the same artifact. A developer runs `tables-prepare` with the
authoring packages they already have, and the local host admits the artifact
exactly as a deployed host does. There is no in-process compile fallback: the
compile branches are deleted, not hidden behind a flag.

`umf-access-generated-executor` has its own binder. It retires in slice U6, and
this change adds that retirement to ADR-010 decision 6 as row 9.

## 4. What fails closed

Each refusal is a diagnostic `{code, path, message}`, with status 1 REFUSED at the
C ABI (SD-039 3.1). None is retryable. Each is raised before any statement runs,
so it never reaches the native-failure classifier. The codes are UPPER_SNAKE with a
family prefix, as in ADR-010 and SD-037. `umf-access` raises them unchanged.

| Code | Raised by | When |
| --- | --- | --- |
| `PREPARED_TABLES_MISSING` | host | `application.umf.json` names no artifact, or the file is absent |
| `PREPARED_TABLES_VERSION` | `admit` | unknown artifact `version`, or an unsupported operation profile or program `version` |
| `PREPARED_TABLES_SHAPE` | `admit` | not JSON, a duplicate member, a missing or extra member, or more than 32 MiB |
| `PREPARED_TABLES_DIGEST` | `admit`, `bind`, `readSets/admit` | `artifactDigest` differs from the pin or from recomputation; a bundle, source, configuration, entry or program digest fails recomputation; or the binding disagrees with the bundle |
| `PREPARED_TABLES_PROFILE` | `admit` | the target or operation profile differs from what the host expects |
| `PREPARED_TABLES_STALE` | `admit` | a module's digests differ from its installation reference, or a deployed module is absent from the artifact |
| `PREPARED_OPERATION_UNDECLARED` | host | the operation or read-set id has no entry |
| `PREPARED_OPERATION_SHAPE` | `bind` | the call shape is not among the entry's shapes |
| `PREPARED_OPERATION_BIND` | `bind` | the inputs do not fit the declared fields, the size is outside the declared bounds, or a matrix batch insert's converted native values exceed 8 MiB |

How each is handled:

- **The `PREPARED_TABLES_` codes stop the host from serving tables.** It does not
  start serving, and every table call reports the code.
- **The head row comparison after admission** keeps its existing codes, such as
  `installed-generation-mismatch`.
- **The operation codes refuse one call.** `PREPARED_OPERATION_BIND` replaces
  today's `SessionError('declared read compilation refused')` for bad inputs.
- **After a statement runs**, native failures are classified as ADR-010 decision 4
  specifies.

## 5. Slices

Each slice is one pull request against main. Sizes are in agent-days. UMF proofs
are operation cases in ADR-010's fixture format, so every generic loop runs them.
Fixture artifacts stay small enough for the size guard.

| # | Repo | Slice | Proof | Size | Depends on |
| --- | --- | --- | --- | --- | --- |
| W0 | UMF | Using Weft 0.4.59 in the authoring CI job, run `bind_json` and `bind_connection_json` over the corpus and compare `dbapiSql`, `sql` and `nativeDescriptionSql`. PR 416, in review. In those members it found the read limit (`LIMIT 1` for size 0 on the connection path) and the matrix item count, and nothing that depends on input values, `after` values or the previous probe. | The findings, listing the operations covered | S, 0.5 | none |
| W1 | Weft | The read limit as a bind parameter; the matrix guard's item count as a bind parameter, or a guard whose text does not depend on it (for example `jsonb_array_length` of the matrix parameter); a refusal, in place of the per-item fallback, for a matrix over 8 MiB of converted native values, with the bound in the export; casts in SQL for every parameter; an export of the program for each call shape (`export_prepared_operation_json`), with the batch-insert program chosen by insert scope; a refusal at prepare time for anything not expressible this way. Release a Weft version. | Weft tests showing that the SQL text of a read and of a matrix batch insert is identical across sizes and item counts, plus a test that an over-8 MiB matrix is refused, plus a published vector file of (entry, call, `bind_json` result) for the corpus | M, 3 to 4 | W0 |
| U1 | UMF | A contract and JSON Schema for `umf.prepared-tables/1`, plus `preparedTables/admit`. | Operation cases for one valid artifact and every admit refusal | M, 2 | none |
| U2 | UMF | `preparedTables/bind`. | Operation cases from the W1 vectors: the parameters and program equal Weft's after canonicalization, and the database cases return the same rows. The database cases cover every carrier, not only the corpus defaults, because W1 replaces Weft's per-carrier native conversion with SQL casts | M, 2 to 3 | U1, W1 |
| U3 | UMF | The issuer, `umf_access.build.prepared_tables.issue_prepared_tables` (per database, all or nothing), and the `umf-access prepare-tables` command. | A round trip, issue then `admit`, for every corpus module, plus refusal tests | S, 1 to 2 | U1, W1 |
| U4a | UMF | The head and correspondence path consume `admit`. | The existing head and correspondence native suites pass from fixture artifacts | S, 1 | U3 |
| U4b | UMF | The reader consumes `bind`. | The table read native suites pass from fixture artifacts | S, 1 | U2, U4a |
| U4c | UMF | The writer consumes `bind`. | The table write native suites pass from fixture artifacts | S, 1 | U4b |
| U4d | UMF | Delete the compile branches and both imports, and add an absence gate: a CI job, modelled on `ci.yml:443-455`, that installs only `umf-core` and `umf-access`, asserts that `umf_codegen` and `weft` are absent, and runs the read and write native suites on PostgreSQL 18. | The absence job | S, 1 | U4c |
| U5 | UMF | Read-set entries in the artifact; `readSets/admit` takes the admitted module instead of the source; read-set lowering moves to `tables-prepare`; SD-037 is amended to match. | Read-set operation cases from the artifact, and the U4d absence job extended to read sets | M, 2 to 3 | U4d, PR 393 merged |
| U6 | UMF | Retire `umf-access-generated-executor` (ADR-010 decision 6, row 9). | Its fixed-query suites pass through `bind`, and the package is removed from the workspace and CI | S, 1 to 2 | U4d |
| R | UMF | `umf-v0.11.0`, carrying U1 to U5. It is a minor version because the `umf-access` signatures change. | `scripts/check-release-versions.py --access` | — | U5 |
| B1 | batten | `tables-prepare` (operator profile, per database) writes the artifact into the prepared deployment folder and records its path and digest in `application.umf.json`. `tables-migrate` refuses when a module's `bundleDigest` differs from the plan's next bundle. | Operator command tests | S, 1 | R |
| B2 | batten | A new `databricks-apps` lock for `umf-access` 0.11.0 (an ADR-025 lock change). The App reads the artifact through `application.umf.json` and fails closed on the section 4 codes. | App end-to-end tests on PostgreSQL 18 and Lakebase serving declared tables and read sets | S, 1 | B1 |
| B3 | batten | Remove `umf-codegen` and `umf-weft` from the App lock again, undoing the addition the owner made on 2026-12-24 (batten PR 296). If PR 296 does not merge, this slice drops out. | A lock check that both are absent, plus B2's end-to-end tests passing against the locked App | XS, 0.5 | B2 |

In total that is about 18 to 22 agent-days. W0, U1 and the contract can start in
parallel now. U2 and U3 wait on W1. U5 also waits on PR 393. U6 can follow U4d
in parallel with U5. The release follows U5, and batten follows the release.

## 6. Alternatives rejected

- **One program per (shape, size).** Reads declare maximums in the hundreds or
  thousands, so the artifact would grow with every bound.
- **Ship Weft's binder, or Weft as a whole, inside `umf-core`.** That would put
  another repository's compiler in the core, when the host needs only
  substitution.
- **Port Weft's per-carrier value conversion into the core.** That would be a
  second copy of Weft logic. Casts in SQL keep it in one place.
- **Make `umf-access-generated-executor` the run-time path.** That adds a
  distribution to the App and covers fixed queries only.
- **Keep an in-process compile fallback for local development.** That is a second
  path, and drift between local and deployed hosts returns through it.
- **Record the artifact digest in the lifecycle ledger.** That needs a schema
  migration for every database. `application.umf.json` is already pinned by the
  approved environment digest.

## 7. Not verified

- Whether any call can produce a matrix over 8 MiB through `bind_json` is unproven:
  `matrix_size` counts converted native values, so it depends on how much each
  carrier's native text grows. W1's refusal makes the design hold either way,
  and its test exercises the refusal.
- W0 compares only the three SQL members, not whole programs, and is still in
  review.
- W0 did not exercise the boolean, float, uuid, timestamp and bits128 carriers.
  W0's finding that no input value reaches the SQL text therefore covers only the
  corpus carriers. U2's database cases over every carrier cover the rest.
- Whether `lifecycle/seeds.py` and `build/catalog.py` import Weft on a run-time
  path. U4d's absence job settles it.
- Whether SQL casts in place of Weft's native value conversion change any
  edge-case value. U2's database cases are the proof.

## 8. Decisions and questions

Settled by this design:

- **There is one artifact per database, and it is all or nothing.** It is pinned
  inside `application.umf.json`.
- **Weft lowers at prepare time, and the core binds.** Size becomes a parameter in
  Weft. An operation that cannot be expressed this way is refused at prepare time.
- **`bind` recomputes the entry digest**, and `admit` checks every version at
  start.
- **Read sets are prepared too (U5).** ADR-010 decisions 1 and 6 already decide
  this.
- **Refusal codes are UPPER_SNAKE** in the `PREPARED_TABLES_` and
  `PREPARED_OPERATION_` families, and they are raised before execution.
- **The change is breaking, in `umf-access` 0.11.0, with no deprecated
  signature.** The generated executor retires in U6.

Decided by the owner on 2026-12-25:

- **The App runs SQL text that the operator profile prepared, checked by the pinned
  digest and with no signature.** The question asked was: "May the App run SQL
  the operator prepared, checked by a pinned fingerprint but with no signature?"
  The answer was: "Yes, accept without a signature."
  - This accepts a security risk: `admit` cannot prove the SQL text derives from the
    source. The pin inside `application.umf.json` and the row rules in the database
    bound that risk, and prepared migrations already rest on the same digest model.
  - A signature can be added later without changing the shape of
    `umf.prepared-tables/1`. It would be a detached signature over
    `artifactDigest`, held beside the pin, and `admit` would check it next to the
    digest.
