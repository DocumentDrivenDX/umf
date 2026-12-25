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
    - id: SD-911
      kind: references
---

# SD-040: Hosts serve tables from results an operator prepared

**Status:** draft, for the owner. Design only; nothing here is built.

A host that serves declared tables needs two authoring packages at run time today.
This design moves both pieces of work to the operator. The operator prepares the
results once. The host then admits and binds them with `umf-core` and nothing else.
UMF's pure-function rule is decided in
[ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md). This design
follows that rule and adds only what is specific to prepared tables.

## 1. The problem, with evidence

A host built on `umf-access` imports two authoring distributions while it runs:

- **`umf-codegen`, at start.** `observe_table_head(_async)`
  (`python/umf_access/src/umf_access/unified/head_session.py:87,99`) calls `_prepare`.
  `_prepare` calls `prepare_table_head` (`lifecycle/head.py:103`), and
  `prepare_table_head` calls `_original_source`. `_original_source` runs
  `from umf_codegen import verify_table_deployment` (`head.py:121`). That verifier
  (`crates/umf-codegen/src/deployment/mod.rs:97-200`) recompiles the whole UMF source
  in the bundle, once with rounding columns and once without. It then checks that
  the canonical JSON equals the bundle. The table reader reaches the same path
  through `_source_for` (`unified/table_reads.py:100`), and so do prepared writes and
  the correspondence check.
- **`umf-weft`, on the first call to each operation.**
  `_TableReader._prepared_for` (`unified/table_reads.py:121-141`) runs
  `from weft import prepare_table_operation_module_json`. It builds one module per
  reader from `{version, target, binding, module}` and then calls
  `module.prepare(op)` or `module.prepare_query(op)` once for each operation. It
  caches the results until the session policy changes. Each request then calls
  Weft's `bind_json` with the call: single or batch, size, cursor and idempotency
  key. `_TableWriter` (`unified/table_writes.py:83`) reuses the same cache.

Neither package is declared by `umf-access` (`python/umf_access/pyproject.toml:12`
lists only pydantic, typing-extensions and `umf-core`). The App therefore has to add
both to its lock by hand. Today that is the agreed stopgap.

The run time needs very little of what these packages do:

- **The head check** reads `configuration`, `expectedCatalog`, `source.utf8` and the
  three digests (`bundleDigest`, `sourceDigest`, `configurationDigest`). It compares
  them with the installation reference and with the `umf_lifecycle_head` row. It
  never uses the DDL `steps`. Recompiling buys one thing: proof that the bundle
  really comes from its source. The operator already obtained that proof when it
  compiled and verified the migration that wrote the head row.
- **Operation lowering** depends only on declaration-time data: the source, the
  module, the profile, the target and the binding. Request values reach Weft only at
  `bind_json` (`test_fixed_query_preparation.py:36-52` asserts this split). Lowering
  can therefore move entirely to the operator.

Hosts that run without authoring packages already exist in two places, and this
design follows their trust model:

- **Prepared migrations.** `umf.prepared-table-migrations/2`
  (`lifecycle/prepared.py`) is admitted against a trusted artifact digest without
  `umf-codegen`. CI proves that the migration runtime installs with no authoring
  package present (`.github/workflows/ci.yml:443-455`).
- **The generated fixed-query path.** `prepare_generated_table_build` lowers at build
  time. `umf-access-generated-executor` then binds without Weft. That executor is a
  separate distribution and covers fixed queries only.

## 2. What "prepared" means

### 2.1 One artifact: `umf.prepared-tables/1`

The operator profile produces a single JSON document for each deployed module at
`tables-prepare` time. It is written by an authoring function in `umf-access`'s
build layer, which needs `umf-codegen` and `umf-weft` (slice U4). The members are:

| Member | Content |
| --- | --- |
| `version` | `"umf.prepared-tables/1"` |
| `target` | `{"profile": "postgresql18" \| "lakebase18", "major": 18}` |
| `issuer` | `{"umfVersion", "weftVersion", "codegenResourceDigest"}`, recorded for diagnosis only and never compared at run time |
| `deployment` | the verified `umf.table-deployment/0.1` or `/0.2` bundle, unchanged, including its `bundleDigest` |
| `binding` | the native binding the reader uses today: `modelJson`, `modelSha256`, `schema`, `nativeLifecycle` |
| `operationProfile` | the table-operation module profile, for example `weft.table-operation-module/0.2` |
| `operations` | one entry for every operation the module declares, keyed by operation id (section 2.3) |
| `artifactDigest` | SHA-256 over the RFC 8785 canonical JSON of every other member |

The artifact is all or nothing. If Weft refuses any declared operation, or the
deployment fails verification, the operator gets no artifact, and the refusal
names the operation. The host never meets a partially prepared module.

### 2.2 The head evidence: a verified bundle in place of a recompiled one

At prepare time the operator runs `verify_table_deployment` and stores the bundle
it returns. At run time the core checks, with no compiler:

1. `artifactDigest` equals the digest the host trusts (section 2.4) and equals the
   recomputed canonical digest.
2. `deployment.bundleDigest` equals the hash of the bundle body without its digest.
   This is the same `hash_value` that `deployment/mod.rs:1820` uses.
3. `sourceDigest` equals the SHA-256 of `source.utf8`, and `configurationDigest`
   equals the hash of `configuration`.
4. The binding agrees with the bundle: `binding.modelJson` equals `source.utf8`,
   `binding.modelSha256` equals `sourceDigest`, and `binding.nativeLifecycle`
   equals `{module, configurationDigest, deploymentDigest: bundleDigest}`. This is
   the check that `table_reads.py:96-104` makes today, moved into the core.

The core returns the bundle that `_original_source` returns today. Everything after
it stays as it is: `_checked_reference`, the head steps against
`umf_lifecycle_head`, and correspondence. Bringing those into Rust is ADR-010
retirement row 9, which this design does not take on.

What changes in trust: the host no longer re-proves that the bundle recompiles from
its source. Instead it trusts the operator's pinned digest, and the head row that
the operator's verified migration wrote. Prepared migrations already rest on the
same model. Owner question 1 asks the owner to confirm it.

### 2.3 The compiled operation modules: one entry per declared operation

Each entry in `operations` has these members:

| Member | Content |
| --- | --- |
| `kind` | `query`, `read` or `write`, taken from the declaration's `body.kind` |
| `declaration` | the `umf.table-operation/0.1` declaration, verbatim |
| `shapes` | one prepared program for each call shape the declaration admits (below) |
| `entryDigest` | SHA-256 over the canonical entry without this member |

A **call shape** is the part of a call that changes the statement, as opposed to
the parameter values. A fixed query has one shape. An ordinary read or write has
at most `single`, `batch`, `single+after` and `batch+after`. Each shape holds the
Weft program with every value left as a parameter source:

- `dbapiSql` and `nativeDescriptionSql`
- `dbapiParameterOrder`, `parameterSources` and `outputs`
- `result` with its guards, `obligations`, `transport` and `version`
- `programDigest`

Fixed queries reuse the existing export, `export_generated_program_json`, whose
format is already checked by `build/generated_native.py:696-740`. The sealed program
plus `nativeInputs` is exactly what the generated executor binds today
(`umf_access_generated_executor/_executor.py:240-290`).

For ordinary operations, Weft must export the same form for each shape. Weft
0.4.55 exposes `program_json()` and `export_generated_program_json()` only on
prepared queries. Slice W0 measures whether `bind_json` on an ordinary operation
changes anything other than parameter values within one call shape. W1 adds the
export if it is missing.

The settled rule is this: if any part of the statement depends on request values
in a way a finite set of shapes cannot express, Weft refuses that operation at
prepare time. The run time never lowers.

### 2.4 Storage, versioning and the trusted digest

- **Storage.** The artifact is a file shipped with the App, next to the deployment
  bundle it replaces. Its `artifactDigest` is written into the App's configuration
  by `tables-prepare`, and both are reviewed in the same change, which is how
  prepared migrations are pinned. The database is not changed. The head row already
  binds `bundle_digest`, which is the revision that matters (section 2.5).
- **Versioning.** The artifact version is `umf.prepared-tables/1`, and its JSON
  Schema lives in `spec/`. A new member or shape means a new major version. The
  core admits only the versions it knows and refuses any other version by name. The
  operation profile and the program `version` (`weft.table-operation/0.1`) are
  checked exactly as `table_reads.py:180` checks them today.
- **Revision.** The deployed table revision is the `bundleDigest`. A migration that
  changes tables, configuration or tolerated lists changes the bundle, and with it
  the digest. A Weft upgrade with the same bundle produces a new `artifactDigest`
  but keeps the revision, so the host accepts it once the operator re-pins.

### 2.5 How the host knows it has the right artifact for the deployed tables

At start, and again whenever it re-reads the head, the host makes four checks:

1. Its pinned digest admits the artifact (section 2.2 checks 1 to 4).
2. The artifact's three digests equal those in the installation reference.
   `_checked_reference` makes this comparison today, against the result of
   recompilation.
3. The head row's `bundle_digest`, `source_digest` and `configuration_digest`
   equal the reference. The existing head steps compare these.
4. The session policy's operation profile and target equal the artifact's.

A mismatch at check 2 or 3 means the artifact was prepared for a different table
revision than the one installed, so it is stale (section 4).

## 3. The run-time interface

### 3.1 Two pure functions in the core

Both functions are registered once in `umf_core_wire::execute_request` (ADR-010
decision 3). Each takes one JSON request and returns one JSON result. They have no
I/O, clock or state.

**`preparedTables/admit`**

- Request: `{"artifact": <UTF-8 JSON text>, "trustedDigest": <hex>, "expect": {"target", "operationProfile"}, "reference": <installation reference>}`
- Result: `{"bundle", "binding", "module", "configuration", "bundleDigest", "sourceDigest", "configurationDigest", "operations": {<id>: {"kind", "entryDigest", "shapes": [<shape names>]}}}`, or a refusal (section 4).
- It takes the text rather than parsed JSON. That way the digest it checks covers
  exactly the bytes the host read, and duplicate members and non-finite numbers are
  refused the same way in every language.

**`preparedTables/bind`**

- Request: `{"entry": <one operations entry>, "call": {"kind": "single" | "batch", "inputs" | "items", "size"?, "after"?}, "idempotencyKey"?}`
- Result: `{"program": <bound program, the shape Weft's bind_json returns today>, "parameters": [<native values in dbapiParameterOrder>]}`, or a refusal.
- It picks the shape from the call, normalizes each input by the declared parameter
  type through the core's existing query codec (the codec behind
  `test_rust_query_codec_vectors.py`), and fills `nativeInputs`. It then checks the
  result kind, guards, obligations and transport. Those checks move into the core
  from `table_reads.py:166-180`.

Lowering stays with Weft, at prepare time. Putting values into a prepared statement
is data substitution, and it belongs in the core so that every language binding
gets it. This follows ADR-010's "Weft lowers to statements", with the lowering done
ahead of time.

The functions hold no state. The host keeps the admitted summary and the parsed
entries in memory, as `_TableReader` keeps its caches today, and passes one entry
to each `bind` call. Cursor tokens, the cursor secret, the scope digest, the head
steps and execution all stay where they are, in the host layer.

### 3.2 What `umf-access` changes

The public signature change is in `umf-access` 0.11.0:

- `observe_table_head(_async)`, the reader and writer factories, and
  `verify_table_correspondence` take `prepared_tables: bytes` and
  `trusted_digest: str` in place of `bundle`. The reference and binding arguments
  are folded in, because the artifact carries the binding.
- `_original_source` calls `preparedTables/admit`. Its `umf_codegen` import is
  deleted.
- `_prepared_for` looks up the admitted entry and calls `preparedTables/bind`. Its
  `weft` import and the module cache are deleted.
- `lifecycle/catalog.py:215`, `ledger.py`, `concurrent.py` and `cli.py` keep their
  `umf_codegen` imports. Those modules are the operator's `umf-table` commands and
  run in the operator profile.

### 3.3 One code path

The local host uses the same artifact. A developer runs `tables-prepare`, which is
fast and uses the authoring packages the developer already has, and then the local
host admits the artifact exactly as a deployed host does.

There is no fallback that compiles in process when the artifact is absent. The
compile branches are removed from `umf_access.unified` and `umf_access.lifecycle`
(`head.py`) rather than kept behind a flag. The fake `weft` module in
`test_fixed_query_preparation.py` and similar tests is replaced by fixture
artifacts.

## 4. What fails closed

Each refusal is a diagnostic `{code, path, message}` with status 1 REFUSED at the
C ABI (SD-039 3.1), never retryable. It is raised before any statement runs, so it
never reaches the native-failure classifier. Codes follow the ADR-010 and SD-037
style: UPPER_SNAKE with a family prefix. `umf-access` raises them unchanged,
without remapping them to a kebab-case `CatalogError` code.

| Code | Raised by | When |
| --- | --- | --- |
| `PREPARED_TABLES_MISSING` | host (`umf-access`) | no artifact or no trusted digest is configured |
| `PREPARED_TABLES_SHAPE` | `admit` | not JSON, duplicate member, unknown `version`, a required member missing or extra, size over 32 MiB |
| `PREPARED_TABLES_DIGEST` | `admit` | `artifactDigest` differs from the trusted digest or from recomputation; or a bundle, source, configuration, entry or program digest fails recomputation; or the binding disagrees with the bundle |
| `PREPARED_TABLES_PROFILE` | `admit` | the target or operation profile differs from what the host expects |
| `PREPARED_TABLES_STALE` | `admit` | the artifact's bundle, source or configuration digest differs from the installation reference |
| `PREPARED_OPERATION_UNDECLARED` | host | the operation id has no entry |
| `PREPARED_OPERATION_SHAPE` | `bind` | the call shape is not among the entry's shapes (for example a batch on an operation prepared for single calls only) |
| `PREPARED_OPERATION_BIND` | `bind` | the inputs do not fit the declared parameters (for example a missing input, a wrong type or out of range) |
| `PREPARED_OPERATION_PROFILE` | `bind` | the program's version, guards, obligations or transport differ from the supported profile |

How each is handled:

- **Missing, shape, digest, profile and stale** stop the host from serving any
  table. It does not start serving tables, and every table call reports the code.
  The head row comparison that follows admission keeps its existing codes
  (`installed-generation-mismatch`, `head-view-catalog-mismatch` and the rest). A
  head row that moved after the host started shows up there as a stale result.
- **The three operation codes** refuse that one call. `PREPARED_OPERATION_BIND` is
  the caller's error. It replaces today's `SessionError('declared read compilation
  refused')` for bad inputs.

Once a statement runs, native failures are classified exactly as ADR-010 decision 4
and SD-037 already specify. Reads produce only `DENIED`, `RETRY` and
`NATIVE_FAILURE`, and writes add `CONFLICT` and `PRECONDITION_FAILED` through SD-035's
refusal table.

## 5. Slices

Each slice is one pull request against main. Sonnet builds and Opus reviews.
Sizes are in agent-days.

| # | Repo | Slice | Proof | Size | Depends on |
| --- | --- | --- | --- | --- | --- |
| W0 | UMF | A spike in the authoring CI job that uses Weft 0.4.55. For every declared operation in the conformance corpus, it calls `bind_json` across call shapes and inputs and records whether `dbapiSql` and `result` vary only by shape. The output is a short findings note in the pull request, not a committed run. | The finding, with the operations it covers | S, 0.5 | none |
| W1 | Weft | Export the prepared program for each call shape of an ordinary operation (`export_prepared_operation_json`), with refusal at prepare time when the operation is not expressible as shapes. Skip this slice if W0 shows an existing export suffices. | Weft tests, plus a published vector file of (entry, call, `bind_json` result) for the corpus | M, 2 to 3 | W0 |
| U1 | UMF | A contract and JSON Schema for `umf.prepared-tables/1`, and `preparedTables/admit` in the core and the wire, with function fixtures for one valid artifact and each admit refusal. | `cargo test --locked`, plus the Python binding test that every fixture classifies the same | M, 2 | none |
| U2 | UMF | `preparedTables/bind` in the core, with differential fixtures taken from the W1 vectors: for each fixture, the core's `bind` result equals Weft's `bind_json` byte for byte after canonicalization. | `cargo test --locked`, plus the fixture comparison in the `python -m pytest` job | M, 3 to 4 | W1 vectors, U1 |
| U3 | UMF | The issuer, `umf_access.build.prepared_tables.issue_prepared_tables`, and the `umf-access prepare-tables` command (authoring, all or nothing), run over the native corpus. | A round trip, issue then `admit`, for every corpus module, plus refusal tests for an operation Weft refuses | S, 1 to 2 | U1, W1 |
| U4 | UMF | Switch the run-time path: the head, reader, writer and correspondence code consume the artifact; the `umf_codegen` import in `head.py` and the `weft` import in `table_reads.py` are deleted; tests use fixture artifacts. | A new CI job, modelled on `ci.yml:443-455`, that installs only `umf-core` and `umf-access`, asserts `umf_codegen` and `weft` are absent, and runs the table read and write native suites on PostgreSQL 18 from a fixture artifact. The existing native suites stay green. | M, 3 | U2, U3 |
| R | UMF | `umf-v0.11.0`, which carries U1 to U4. It is a minor version because the `umf-access` signatures change. | `scripts/check-release-versions.py --access` | — | U4 |
| B1 | batten | `tables-prepare`, in the operator profile, writes the artifact and pins its digest in the App configuration. `tables-migrate` refuses when the artifact's `bundleDigest` differs from the plan's next bundle. | Operator command tests | S, 1 | R |
| B2 | batten | The App passes the artifact and the pinned digest to `umf-access` 0.11.0 and fails closed on the section 4 codes. | App end-to-end tests on PostgreSQL 18 and Lakebase serving declared tables | S, 1 | B1 |
| B3 | batten | Remove `umf-codegen` and `umf-weft` from the App lock. | A lock check that both are absent, plus the B2 end-to-end tests passing against the locked App | XS, 0.5 | B2 |

In total that is about 14 to 17 agent-days. W0, U1, and the contract draft can
start in parallel today. U2 waits on W1's vectors, and U3 on W1's export. The
release follows U4, and batten follows the release.

## 6. Alternatives rejected

- **Ship Weft's binder, or Weft as a whole, inside `umf-core`.** This would put
  another repository's compiler inside the core. The host needs only substitution.
- **Make `umf-access-generated-executor` the run-time path.** It adds a third
  distribution to the App, it covers fixed queries only, and it would keep a second
  path beside the reader. This design reuses its export format instead.
  Retiring that executor in favour of the artifact is separate work, and it should
  follow U4.
- **Keep an in-process compile fallback for local development.** That would be the
  second path the task forbids, and it is how drift between local and deployed
  hosts would come back.
- **Record the artifact digest in the lifecycle ledger.** That needs a schema
  migration for every installed database. It also adds nothing, because the head
  row already binds the bundle digest, and the App's pinned digest covers the
  lowering.
- **Lower per call in the core.** This would duplicate Weft and break ADR-010's
  split between them.

## 7. Not verified

- Weft's source was not available here, because the wheel is not installed. What
  this design says about the shape of prepared programs comes from the caller code
  and its tests. Whether one shape per call kind is enough is exactly what W0
  checks.
- How much normalization `bind_json` does for each parameter type (decimal, time
  and UUID canonical forms) is not confirmed. U2's differential fixtures are the
  proof.
- Whether `lifecycle/seeds.py` and `build/catalog.py` import Weft on any run-time
  path. `architecture.md:716-723` lists them, and U4's absence job will settle it.

## 8. Decisions and questions

Settled by this design:

- **There is one artifact per module, and it is all or nothing.** The host never has
  to reason about operations that are only partly prepared.
- **The core binds and Weft lowers.** This follows ADR-010.
- **The artifact is trusted through a pinned digest plus the head row.** There is no
  signature and no database change, which matches prepared migrations.
- **Refusal codes are UPPER_SNAKE in two families**, `PREPARED_TABLES_` and
  `PREPARED_OPERATION_`, and they are raised before execution, outside the
  native-failure classifier.
- **The change is breaking, in `umf-access` 0.11.0.** No deprecated signature is
  kept, because one code path is the point.

For the owner:

| # | Question | Recommendation |
| --- | --- | --- |
| 1 | Can the host stop re-proving at run time that the bundle recompiles from its source, and trust the operator's pinned artifact digest plus the head row that the operator's verified migration wrote? | Yes. It is the same trust model as prepared migrations, and recompiling is exactly the work that needs `umf-codegen`. |
| 2 | SD-037 (read sets, draft) lowers each read set through Weft per call (`lowerReadSet`), which would put Weft back into the App. Should read sets also be lowered at prepare time into this artifact, as one more entry kind, with the core binding them? | Yes. Amend SD-037 before its slices reach the host, or the App lock regains `umf-weft`. |
