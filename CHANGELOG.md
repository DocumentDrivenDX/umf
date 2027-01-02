# Changelog

Releases are cut by pushing a tag `umf-vX.Y.Z` (see AGENTS.md). Rust, SDK, `umf-core`, `umf-codegen` and
`umf-access` share one version. The UMF document format version (currently 0.10.0) is separate.
Earlier detail is in git history and on the GitHub Releases page.

## [0.10.26] - 2027-01-01

- Added: the `umf-app` engine (PRs 456 to 469): `app.evaluate`, `app.validate`, `app.derive`, `app.preview` for reads and
  writes, `app.lower`, `app.bind`, `app.interpret`, `app.samples` and `app.checks`, the `umf.app` 0.2.0 package, the
  `tx/2` decision functions and their Python and TypeScript interfaces. `createAppEngine` is exported by the
  WebAssembly package.
- Added: the WebAssembly browser package `@umf/core-rust-wasm` is published to npm with the SDK. It exports `./pkg/*`,
  so a consumer builds `createAppEngine` from the raw module. It is assembled from the verified `linux-x86_64` SDK
  archive of the release and published through the same Trusted Publishing workflow, which first refuses to publish
  anything if the package has not had its one-time bootstrap publish.
- Release: 0.10.25 was cut only in part (its tag, the PyPI packages and the `umf-core` crate); 0.10.26 is the first
  version in which every crate, npm package and the GitHub release carry the same number, including
  `umf-truss-storage`.

## [0.10.25] - 2026-12-31

- Added: the `umf-truss-storage` crate, published with the other release crates, and the `truss/contractVersions`
  operation of the shared request dispatch (`umf-core-wire` feature `truss`, off by default; the Node, Python, WASM
  and C bindings enable it). It reports the settled `umfk1` and wire contract versions.
- Added: the dispatch operations `model/evaluatePreparedCoreRecordValues` and
  `model/encodePreparedCoreKeyTupleHex`, the stateless equivalents of the `umf.prepared-abi/1` `evaluate` and
  `encode_key` exports, with operation cases under `fixtures/key`, a differential test of the WASM ABI exports against
  the dispatch and the ADR-010 record of what the ABI does that the dispatch drops. The Go corpus skips the four
  cases whose text carries an unpaired surrogate escape, which the C ABI's JSON face refuses.

- Fixed: a foreign-key violation (SQLSTATE 23503) now reports the wire error code `REFERENCE_MISSING` instead of
  `CONFLICT`, so an application can tell a missing reference apart from an identifier collision without a follow-up
  read. Unique and primary-key violations (23505) keep reporting `CONFLICT`. The envelope shape is unchanged; the
  published description and generated clients admit `REFERENCE_MISSING` as a known code.
- Added: `umf-access` binds a `{"kind": "limit"}` operation parameter source from the program's `nativeLimit`,
  the form Weft emits once the read limit is a bind parameter instead of SQL text. Programs without that source
  bind as before. A `limit` source whose `nativeLimit` is absent or not a positive integer is refused with
  `invalid operation JSON`. A Weft release that emits the source needs this UMF release.
- Python: `umf.register_actions(registry, engine=None)` registers the installed Actions package with the Rust
  validator as its semantics, like JavaScript's `registerActions`, and `umf.CodegenEngine` is exported so one engine
  can be reused. A Python semantic callback that raises a `UmfCoreError` control failure (`RESOURCE_LIMIT`,
  `DEADLINE`, `CANCELLED` and the rest of that set) now makes validation raise it instead of reporting a diagnostic.
- Python `umf-core` gains `catalog_resource_profile()`, the explicit catalog resource scope of CONTRACT-001. Inside
  `with catalog_resource_profile():` a document may hold 1,000,000 JSON values instead of 100,000 when it is read,
  written, validated or checked with the `inspectDdd` adapter operation. The larger limit holds only for the thread
  and task (its `contextvars` context) that entered the block; tasks and threads started inside it keep the ordinary
  limit. The default is unchanged, and more than 1,000,000 values is still refused with
  `LIMIT`.
- Inside the catalog resource scope of CONTRACT-001 one validation may execute 50,000,000 constraint instructions,
  so a catalog the scope admits is no longer refused by that ceiling. Outside the scope the ceiling stays
  5,000,000 (CONTRACT-080). The JavaScript `validateDocument`, `readDocument`, `writeDocument` and
  `inspectExtensionKinds` now follow `withCatalogResourceProfile`.

## [0.10.24] - 2026-12-22

- Fixed: the `umf-migration-runtime` wheel attached to the 0.10.23 GitHub release could not apply any prepared
  migration, on either profile. Its catalog checks import `identity_functions` and `identity_install`, which the
  wheel did not contain (`ModuleNotFoundError: No module named 'umf_migration_runtime.identity_functions'`). Only
  that release asset was affected; the PyPI packages (`umf-core`, `umf-access`, `umf-codegen`), the npm SDK and
  the crates were not. The wheel now ships the two modules. What the signer and the verifying
  functions share moved to `umf_access.lifecycle.identity_profile` (standard library only);
  `umf_access.unified.signed_identity` still exports the same names. The runtime also exports
  `write_identity_key` and `remove_identity_key`, so an installer that has only the runtime can store and change
  the signing key.
- New checks. CI applies a prepared per-person and a prepared shared install on PostgreSQL 18 with the runtime wheel
  alone, including key writes, and checks every built wheel for imports of its own modules that it does not contain
  and of UMF or Weft packages it does not require. The release runs the same wheel check on every wheel, the same
  native install with the built runtime wheel on Linux x86_64, and loads every Node export of each SDK tarball.

## [0.10.23] - 2026-12-22

- Proposed `umf.signed-identity/0.1` profile (ADR-008, SD-034, CONTRACT-087): many people through one native
  person role. The host signs each transaction's identity (kind, subject, in-app roles, groups) with HMAC-SHA-256
  under a key the installation holds, bound to that backend, transaction start and virtual transaction id, for at
  most 300 seconds (60 by default). Functions in the install schema verify the value. Row rules show no rows for a
  missing or bad value, and the session check raises SQLSTATE 28000. A value is accepted only on the installed
  `identityHostLogin`, or on `identityBatchLogin` for batch work when one is named.
  - Installation refuses a host or batch login that holds more than its SET-only role or reaches a role with
    superuser, bypassrls, createrole or replication (`identity-login-invalid`). It also refuses a key that another role
    can read, with or without INHERIT. The owner role and its members, superusers, predefined `pg_` roles and the
    roles named in `identityKeyReaders` with their members are accepted; each of them can sign as anyone. A key
    write is refused while statement logging could record it (`identity-key-logged`). Generation ingress (G11) and `memberOf`, `memberOfRole` and
    `currentPrincipal` rules are refused with the profile.
  - `SharedRolePolicy` leases sign per transaction in both session adapters. They check the login before signing,
    keep one identity per caller transaction and restore a caller's settings.
  - Saved write results belong to the signed kind and subject (`umf.table-outcome/0.2`), and UMF operations are
    admitted on the shared roles.
  - Not yet covered: the generated bindings accept only the per-person identity, and no UMF operation runs end to
    end on the shared roles in UMF CI, which has no Weft. Installations without `identityProfile` are unchanged.

- Generated PostgreSQL `numeric` columns use unconstrained `numeric`, with a CHECK that the stored
  value equals its `numeric(p,s)` cast. Inserts that would round at the declared scale are refused
  (CONTRACT-081). Catalog `typeMod` for those columns is `-1`. `information_schema` reports null
  `numeric_precision` and `numeric_scale`; declared precision remains in the CHECK. Numeric precision
  widening keeps the unconstrained column type and replaces the domain CHECK. Generated
  `timestamptz` columns with declared precision below 6 use the unconstrained type, a CHECK against
  `timestamptz(p)` and, for transaction-timestamp defaults, `CURRENT_TIMESTAMP(p)`. Precision 6 and
  omitted precision keep microsecond storage; PostgreSQL rounds a finer fraction before CHECK.
  PostgreSQL `bool` still accepts text tokens such as `'1'` and `'yes'` because the input cast runs
  before constraints. D1 STRICT INTEGER boolean columns still convert `1.0` and text `'1'`/`'0'` to
  `0`/`1` before CHECK. SQL Server `bit` projection reports a residual because bit assignment stores
  any nonzero value as `1`, and a CHECK cannot see the original value. CONTRACT-068 remains the
  Python carrier rule that only a boolean is a boolean.
  Deployment bundles compiled with the earlier column types still verify. Migrate them from the same
  source with reviewed `change-column-type` (`pg-cast-v1`) and `replace-check` markers before other
  changes to those columns. Compilation refuses a column's move between rounding and unconstrained
  storage when the installed row policy SQL names that column, including when the policy reads a
  different table's column of the same name.
  **Re-plan required:** migration plans written by an earlier compiler are no longer guaranteed to
  verify. A plan whose next bundle keeps the earlier column shape fails with
  `TABLE_MIGRATION_REPLAN_REQUIRED` (`migration-replan-required` from `umf-access`) when it still
  recompiles exactly from its sources, and is otherwise refused as differing from recompilation.
  Plans already stored in an installed ledger are the exception: `umf-access` accepts them on that
  signal with their plan and chain digests, so the history can be extended. An earlier plan whose
  next bundle has no such column verifies as before, even where a new compilation would now refuse
  the request or reset a column default.
- pack-tools now interprets the `length` member on TableSpec `VARCHAR` columns, emitting
  `VARCHAR(n)` in PostgreSQL DDL and `String(n)` in SQLAlchemy models. `length: null` means
  unbounded `VARCHAR`, lengths above PostgreSQL's 10485760 limit are refused, non-VARCHAR lengths
  keep their not-generated warning, and foreign keys between VARCHAR columns of different lengths
  are still emitted.

- The Python `validate_document` binding classifies host graphs that revisit an ancestor list or
  mapping as `CYCLE`, checked before the nesting-depth budget as CONTRACT-001 requires.
  Such inputs previously surfaced as the generic `LIMIT` code.

- The `umf core` and `umf metamodel` CLI read paths now bound their input. `umf core` reads a batch
  line by line and limits each request line to 256 MiB excluding its newline, with no limit on the
  stream as a whole; an oversized line receives a coded `RESOURCE_LIMIT` error envelope and the rest
  of the batch is still answered. `umf metamodel` stdin and `--input` reads are limited to 32 MiB
  and refuse larger input with a transport-limit message.

- Table migration gates now match SQL clause keywords only outside quoted identifiers and string
  literals. A reviewed NOT NULL relaxation or tightening compiles when a retained column name itself
  reads like a clause (for example `review NOT NULL DEFAULT state`) instead of being refused as an
  unsupported semantic change; the G02 backfill step annotations stay on the real ADD COLUMN /
  SET NOT NULL / CHECK / SET DEFAULT steps when appended column names embed clause text; and G11
  policy `meaningDigest` values no longer split `USING` / `WITH CHECK` inside quoted column names or
  double-quoted group-role names rendered inside E-string literals. Digests of ordinary compiled
  policies are unchanged.

- Optional SQL containment (`check_sql_containment`, `umf-sql-check`) refuses qualified column
  references: only unqualified column names and `*` pass the column-reference rule, and qualified
  forms refuse with `SQL_COLUMN_REFERENCE`, including three-part references naming a table outside
  the policy inventory. PostgreSQL reads `relation.attribute` as a function call when the attribute
  is not a column, and this profile carries neither FROM/alias scope nor a column inventory, so
  syntax alone cannot resolve qualified references. Regression coverage lives in
  `tests/lifecycle/test_sql_containment.py`.

- JSON-LD flatten (CONTRACT-026, US-026 AC8) accepts full target context documents and keeps the
  compacted graph array. It issues local `_:bN` labels consistently, retains unique types across
  merged descriptions, and deduplicates equal numeric and JSON values without changing list order.
  Omitted ID-only declarations are reported and block the candidate under `lossPolicy: "reject"`.
  The regular Bun suite compares live exports with the pinned W3C expectations and checks the stored
  independent PyLD results separately. It also covers the authored cases and verifies byte-identical
  JSON and YAML round trips for each live export.

- JSON-LD framing now compacts absent-property null defaults using the effective context, including
  property and type scopes. Defaults under index and type mappings can use a compatible alias,
  vocabulary suffix, compact IRI, or full IRI. If the resulting key defines a map container, the
  default appears under `@none` or its alias. Otherwise it appears directly under the key. The
  default is `null` or an empty array when array compaction is disabled or the container requires
  an array. Marker-like strings in source values and JSON literals are preserved.

- JSON-LD framing (CONTRACT-026) now implements the JSON-LD 1.1 framing algorithm: wildcards, value
  and node patterns, `@default`, `@embed`, `@explicit`, `@requireAll`, `@omitDefault`, `@reverse`,
  `@included`, `@graph` and container maps, blank label pruning and `omitGraph`. Invalid frames and
  missing contexts return blocked reports with `JSONLD_FRAMING_BLOCKED`. Dropped frame or source
  content is reported as `JSONLD_EVENT`, blank node labels are reissued as the algorithm requires, framed candidates keep the original source archive, and deep
  or exponential embedding stops at a resource limit. In JSON-LD 1.0 mode an ordinary array under an
  `@list` container is no longer rejected as a list of lists. `tests/jsonld/framing.test.ts` leaves
  `scripts/known-failures.txt`.

- Bit128 codecs and dataset validation reuse their compiled schema engine and registry per thread
  for ordinary calls without live controls, charging the same construction work on cache hits. Calls with custom
  limits or live controls construct resources on each call. `decodeBit128Record` now refuses a parsed JSON `null`
  token for a composite column with `BIT128_LAYOUT`, including whitespace-padded text, while a native slot-level
  null still decodes as declared absence (CONTRACT-076). `tests/uuid-file-model.test.ts` leaves
  `scripts/known-failures.txt`; `tests/uuid-mixed-model.test.ts` now passes and joins
  `tests/projections/ddd-postgresql-tables-indexes.test.ts` in the nightly `scripts/slow-tests.txt` suite.

- G11 Field replacement now admits new insert/upsert bindings for added Fields (so several fill targets
  compile), relationship ends that name a Key in `via` policies, replaced Keys whose Record moved, and
  generated domain CHECKs, which discovery 0.3 now points at the Field domain in `oldPath`/`newPath`.
  G11 plan steps keep the released numbering from `step-90000`; its test's one step-id assertion now
  expects that exact sequence. Discovery 0.3 also resolves a replaced Key's `oldPath` in the predecessor.
  Its test leaves `scripts/known-failures.txt`.

- JSON-LD framing (CONTRACT-026) merges named graphs into one default-graph node per identifier unless
  `frameDefault` is set, as the pinned oracle does, and accepts a frame `@context` given as a supplied
  URL or array. Flattening with a `null` target context now matches flattening without one. The pinned
  flatten and framing corpora do not yet pass.

- RDF to JSON-LD conversion (CONTRACT-026) now follows the standard serialization rules: duplicate
  statements collapse, `rdf:nil` and well-formed collections become lists (shared or cross-graph cells
  stay nodes, and JSON-LD 1.0 keeps nested list cells), named graphs merge with their node, shared
  compound literals are not inlined, and `useNativeTypes` keeps every digit of integer and double
  lexical forms. Extra compound-literal properties are a reported or rejected loss. Blocked reports use
  `JSONLD_FROM_RDF_BLOCKED`, with the specific cause in the message. Its test leaves
  `scripts/known-failures.txt`.

- TableSpec import preserves nested opaque source content within a bounded evaluator depth for the
  pinned tagged-tree schema. The ordinary document admission limit still applies (CONTRACT-001).
  Sources beyond the evaluator or document limit return a coded `LIMIT` during import. Boundary
  tests cover exact export through Rust and the public wire, and the deep JSON equality suite
  leaves `scripts/known-failures.txt`.

- Bit128 carrier-schema projections (`CONTRACT-076`): proposals now refuse with the coded
  `BIT128_PROJECTION` error under either loss policy when an unknown element qualifier
  (`UNKNOWN_KEY_QUALIFIER`, `UNKNOWN_FACET`, `UNKNOWN_FACET_UNIT`) is attached to the field being
  projected, instead of warning while still emitting native output; qualifiers elsewhere in the
  document remain retained diagnostics. Model projections are unchanged: they keep raising
  `BIT128_MODEL_SOURCE` for unknown facets, and text-grammar UUID targets stay report-only, so
  strict model projection blocks them with the explicit grammar/collation residual. The covering
  tests `tests/uuid-native-projection.test.ts` and `tests/uuid-model.test.ts` pass and leave the
  quarantine list.

- The Rust JSON Schema inspector's qualified Draft 2020-12 profile (`CONTRACT-002`, US-002 AC1/AC2) again admits
  the constructs the pinned fixtures use: resolvable string `$ref` values, absolute `$id` URLs alongside relative
  names, string `title` annotations, scalar `type` including `array` and `null`, and object- or boolean-valued
  `items`. Inspection uses the compiler's resolved schema positions and reports incomplete interpretation when
  a reference cannot be qualified, targets a non-schema position, or forms a cycle on the same instance.
  Tuple-form `items`, unknown keywords and dialects, dynamic-reference shapes and unsafe numerics remain
  outside the profile.
  Matched validation vectors for the Order fixture and the reference bundle are pinned against independent
  Draft 2020-12 oracles in the Rust evidence tests; round-trip and edit-safety coverage is unchanged.

- Action declaration inspection and assessment (`CONTRACT-900`, US-900) enforce exact dependency meaning end to
  end: a stripped native Action owner no longer downgrades its own registration to unchecked (no spurious
  `SEMANTICS_UNCHECKED` for exactly registered actions), and validation warnings co-located with declared
  obligations or their dependencies now flip `declaredCompatible` to false like capability claims. Rule compilation,
  admission and identity selection refuse resolved Records/Keys/Fields that carry uninterpreted meaning (`future`
  members or non-empty extensions), and selector component inputs require an exact `{module, element}` field
  reference, closing the `document:'foreign'` bypass. Empty `extensions:{}` remains legal.

- `inspectActions` reconciles native availability warnings narrowly for the DDD binding case: only the two exact
  native diagnostics claiming an unavailable version (`Exact extension version unavailable; content retained`) or a
  separately interpreted profile (`Referenced native meaning requires a separately interpreted action profile`) are
  dropped, and only for element content an inspected action binds through `dddOperation` while the caller registry
  registers `umf.ddd` semantics at exactly the declared version, because the registered owner interprets that content
  through the merged validators. Every other namespace keeps its diagnostics — a vocabulary registered with even a
  no-op validator, or `umf.ddd` content not bound by any `dddOperation`, still surfaces its unchecked meanings
  (`CONTRACT-900`). The tutorial rule example asserts the completed-inspection contract instead of the former
  blanket warning.

- Ambiguous PostgreSQL catalog captures are preserved at import for inspection instead of being refused:
  duplicate qualified relations and duplicate column names survive UMF JSON/YAML and native capture export
  (capture-time duplicate rejection removed). One shared ambiguity guard (`POSTGRESQL_CATALOG_AMBIGUOUS`)
  refuses every catalog-derived classification answer that would rest on a single observation: field,
  nullability (including strict mode), facet, key (components match name and position) and cardinality
  (correlation only sees classified column kinds); `findPostgresqlCatalogRelation` throws on duplicate
  qualified matches; record classification still blocks whole-record publication with its member
  identity/order diagnostics; and `projectPostgresqlToAvro` blocks or refuses duplicate-column/duplicate-relation
  sources (CONTRACT-015, CONTRACT-034, US-015 AC6). Behaviour for unambiguous captures is unchanged.

- The documentation site no longer publishes pack source PDFs.

- The `validateDocument` admission boundary now performs ancestor-cycle detection while encoding
  the request wire in both the Node and WASM bindings, and the ancestor check runs before the
  nesting-depth budget, so a host graph containing a cycle refuses with the coded `CYCLE` error
  (`Cyclic value`) instead of being reported as `RESOURCE_LIMIT`. `CONTRACT-001` documents that
  unadmittable host graphs throw coded errors at `validateDocument`; the affected tests assert the
  coded refusal instead of the depth limit.

- Registry construction (`CONTRACT-907`, US-904 AC9): a `Registry` created through the initialized public entry
  point now receives the shared native/WASM engine automatically instead of rejecting kind opt-in with
  `EXTENSION_KIND_RUNTIME_REQUIRED`. Explicit engine injection remains supported, kind catalogs stay opt-in via
  `{kinds:true}`, atomic registration refusals are unchanged, and a low-level registry built without any shared
  runtime still rejects with `EXTENSION_KIND_RUNTIME_REQUIRED`. Contract text and the extension-kinds composition
  test were updated to the intended behavior; no runtime code changed.

- `proposeAvroNodeEdit` again returns the shipping node-edit proposal report
  (`spec/extensions/avro/node-edit-proposal.schema.json`) instead of the `umf-r5-avro-candidate/0.1.0` envelope, which
  the opt-in Rust core operation keeps (CONTRACT-007). `validation.diagnostics` and `validation.complete` are those of
  `inspectAvro` on the proposed document; `validation.valid` reports candidate UMF/payload admission, which the schema
  pins to `true`, so a returned candidate can carry error diagnostics. The frozen wire-case fixture hash is re-pinned
  for the regenerated proposals. `tests/avro/candidate-edit.test.ts` passes and leaves the quarantine list.

- OpenAPI inspection (`CONTRACT-011`, US-011 AC2) of a document retaining unknown tagged representation fields no longer
  throws `Unknown tagged representation fields prevent native rendering` from the strict native renderer before object
  validation. Inspection now runs the pinned object and embedded-schema checks on a copy withheld of those fields, so
  structurally invalid candidates still refuse with `OPENAPI_OBJECT_SCHEMA` diagnostics while valid ones disclose the
  withheld content through `OPENAPI_REPRESENTATION`; native export still refuses documents that would discard
  representation content.
- The OpenAPI resolver refusal assertions in `tests/openapi/dynamic.test.ts` and `tests/openapi/references.test.ts` are
  reworded to the exact boundary messages emitted for the same negative conditions; fragment-bearing evaluation scopes,
  unindexed scopes and wrong-role reference targets are all still refused, and the wrong-role assertion now isolates the
  role mismatch with a parameter-valid target.

- `registerActions` again refuses a registry that already holds the Actions package version (`DUPLICATE_VERSION`,
  `CONTRACT-900`). `CONTRACT-900` now documents the `value` obligation that `inspectActions` emits for each read or
  write frame `fields` entry.

- Portable Action Plan inspection (`CONTRACT-902`) reports a digest mismatch or an unreadable context container as a
  typed ineligible result instead of throwing, keeps the parsed plan (including uninterpreted members) on blocked
  results, refuses over-deep plans with `PAP_LIMIT`, negative zero, lone surrogates in capability claims and frame
  identities over 256 units, accepts a plan at its JSON node bound, and no longer caps action claim evidence at 64.

- JSON-LD scoped nesting (`US-026-AC5`): the `@nest` blocked negative control now checks both the stable
  `JSONLD_EXPANSION_BLOCKED` diagnostic code and that the message names the invalid `@nest` value, because the
  code alone is a catch-all for expansion failures and would not prove the rejection reason; the blocked result
  and the positive controls stay checked. Test-only change; no runtime behaviour altered.

- Parquet-to-Avro projection (`CONTRACT-035`) now locates Arrow refinement issues at the file metadata entry
  that carries the embedded Arrow declaration (`/key_value_metadata/<index>/value`), keeping the decoded field
  path in the issue detail instead of using it as the main issue location. Map lowering applies the inspected
  map-value nullability when wrapping the lowered value, so an optional value keeps its Avro null union while
  key requiredness and container optionality remain independent; a key-only map still lowers its value as
  `"null"`. Strict-policy blocking on loss and the reported-loss policy are unchanged.
- The PostgreSQL native bundle tests assert refusal by stable error codes instead of pinned prose: unknown AST
  edits and raw codec loss on `exportPostgresqlSql` must refuse with `POSTGRESQL_CODEC_LOSS`, unknown extension
  representation content with `POSTGRESQL_REPRESENTATION`, and NUL-bearing import sources are still refused.
  Test-only change; no runtime behavior altered.

- Iceberg table admission (`CONTRACT-021`, US-021 AC3/AC6) again refuses invalid known shapes through import
  and edit candidates independently of JSON key order: the structural validation view now lets the actual
  `format-version` token reach the pinned grammar's version-conditioned branches, so each version's required
  roots, nested partition/sort field and spec requirements, integer identifiers and the single-source rule
  apply to the document's real version instead of walk-order ordinals. Alphabetically reordered valid
  metadata still imports; unknown format versions and unresolvable references remain preservable with
  incomplete-context diagnostics; frozen table corpus statuses and round-tripped exports are unchanged.
- TypeSpec semantic graphs (`CONTRACT-013`, US-013 AC6) no longer throw `TYPESPEC_HOST_RESPONSE`
  ("Compiler returned a different root count") when native compilation fails. A failed-compilation host
  response deliberately carries zero roots and zero nodes; the strict successful-compilation root-count
  validator now runs only for valid responses, so a failed compilation returns a `blocked` graph with an
  empty node list and the compiler diagnostics retained in its compilation report. Unresolved selection and
  strict-check behaviour for successful compilations are unchanged.

- GraphQL SDL schema-mode import now validates default-value literals against their declared input types, so an
  invalid literal such as a string default on a built-in `Int` argument refuses with `GRAPHQL_SCHEMA` instead of
  importing. Built-in scalar shapes, enum membership and input-object field shapes are checked when the target type
  is declared in the document; custom-scalar literals remain opaque and round-trip unchanged.
- Core evolution inspection (`CONTRACT-083`) again meters nonlinear comparison work before executing it: every
  admitted source now reserves the frozen element/index collision bound (element-count square, relationship
  endpoint scans and key-field reference scans) before its document validation runs and before the definition
  diff starts, so a document whose addition count exhausts the one-million charged-work budget refuses with
  `LIMIT` instead of returning classification diagnostics. Each admitted member's presence check reuses the
  validated after document. The source copy retained in each original presence receipt is reserved before
  cloning, and the evaluator and receipt validation draw from the same work ledger. The limit-refusal messages are
  restored to the frozen wording pinned by the predecessor: "Compact dataset JSON traversal/copy/semantic
  budget exceeded" for semantic work and "Compact source/input serialized bytes exceeded" for aggregate
  serialized input bytes; codes and thresholds are unchanged.

- Delta Parquet checkpoint recovery agrees again with the frozen native snapshots: projected-log view warnings
  belong to the recovery section (`/recovery/checkpoint*` for V2, replay remap for V1) instead of a duplicated
  `/projection` block, V2 sidecar projection diagnostics precede derived-checkpoint replay diagnostics, the
  `DELTA_SIDECAR_SCOPE` warning carries its pinned wording, and unconvertible typed Parquet values report
  `Logical <kind> requires a Delta-specific conversion at <path>` rather than a generic message.

- Transactional action profile v2 (`CONTRACT-911`) tightens admission of tx/2 read bindings, identities and
  continuation cursors. Breaking changes: integral cursor and `step.last` keys beyond ±(2⁵³ − 1) are now refused
  instead of being carried through lossy binary64 readers; record-less serialized reads serialize per strict binding
  admission, so previously accepted outputs change; and public Rust construction breaks because
  `ReadDecl::resolve_params`, `ActionPred`, `ActionLookup` and `SelectSpec` param resolution now return `Result`
  while `InvokeRequest.cursor` is a typed `Option<Cursor>` rather than `Option<serde_json::Value>`. The codegen
  crate enables `serde_json`'s `arbitrary_precision` feature, which reaches every UMF crate that links codegen.
  `umf-cli`, Bun, PyO3, Node and WASM paths were not exercised with these changes; CI covers the rest.
- Bit128 projections accept a relationship `targetMultiplicity` maximum written as the JSON number `1` in addition
  to the string form `"1"`; any other maximum still requires an explicit association Record. A projected field
  without its own column keeps the carrier's column name instead of being emitted with an empty field name. (#264)
- Bit128 carrier projection refuses native identifiers before SQL generation when they contain NUL bytes, exceed the
  PostgreSQL 63 or SQL Server 128 character bound, or break the SQL Server initial-subset ASCII grammar, and when
  lowered SQL Server column names collide under the selected case-insensitive profile. (#264)
- Bit128 decimal slot tokens keep their declared scale: canonical digits times the power of ten are re-expanded to
  exactly the declared fractional digit count instead of reading a trimmed power as the source scale, which had
  corrupted tokens such as `1234567890123456.7890` into shifted or truncated slots. (#264)
- Bit128 layout validation accepts only explicit Field btree/unique indexes: index objects carrying keys beyond
  `name`, `kind`, `on` or `unique` are refused. (#264)
- The bounded catalog resource scope now reaches `copyJson` and `writeJsonValue` as well as the JSON-value readers:
  inside an explicit opt-in profile the finite value budget is raised for copy re-admission and receipt-side
  serialization, while the ordinary scope and every other bound stay unchanged. (#265)
- GraphQL AST export no longer carries empty optional lists (`directives`, `interfaces`, `arguments`) that the
  Apollo mapper emitted as empty arrays, so pinned schemas round-trip byte-exactly through JSON and YAML without
  those nodes. (#265)
- The lexical compatibility overlay rescues masked documents whose residual text declares nothing by handing Apollo
  a discardable anchor declaration; the anchor is cleared from the kept AST, a residual definition beside the anchor
  keeps the original parse error, and schema-mode import of an overlay-only document reports a plain
  declaration diagnostic instead of an Apollo end-of-input artifact. (#265)
- The pinned upstream schema corpus test `US-009-AC7` runs under the runner's documented 120 s per-test allowance,
  matching the cost of its full JSON/YAML round trip under a debug addon; its assertions are unchanged. (#265)
- The table migration compiler restores the frozen 0.3/0.4 plan shape for retained-field fills: the relax/tighten
  gate now compares the expected column clause in renderer order, an existing-column backfill under options 0.3 and
  0.4 emits a single effect instead of a redundant `SET DEFAULT` or a duplicated not-null tightening, and G02
  derived-fill regrouping runs after synthetic step ids are assigned so plans keep their established step identity
  and phase layout. Regenerated metamodel manifest and action plan identity digests reflect the changed Rust
  resource bytes. (#266)
- The TableSpec split-bundle test suite asserts the stable admission boundaries explicitly: a one-file input is
  refused by the generic 2–1000 path-count guard, and the "at least one `columns/*.yaml` file" requirement is
  exercised independently with `table.yaml` plus an opaque sidecar and no columns. Test-only change; no runtime
  behavior altered.
- Table lifecycle source admission (CONTRACT-081) keeps phase-specific retained-source checks inside the phased
  JSON profiles: options 0.4/0.5/0.6 plans run a bounded preflight that refuses malformed retained sources with
  located `TABLE_DEPLOYMENT_UNSUPPORTED` diagnostics before any plan effect is produced. G03 applies its
  1 MiB limit to each decoded default literal, so larger retained documents can migrate. Unselected discovery
  and options 0.2/0.3 plans continue to accept valid YAML deployments. Selected discovery
  rejects non-JSON retained sources at each side's `/source/format`, refuses unknown discovery selectors at
  `/selector`. Both discovery paths require exact source recompilation of both bundles before reporting candidates. G11
  Field-replacement admission additionally requires the complete authored `seedSets` array to remain unchanged
  and compares authored CHECK declarations rather than rendered constraint SQL, so distinct CHECK expressions
  emit ordered `dependency-drop`/`dependency-add` steps around their exact Field carriers. The Node default
  `compileTableMigration` root returns `blocked` results for these non-control admission refusals instead of
  throwing. Regenerated metamodel manifest and action plan identity digests reflect the changed Rust resource
  bytes.

- The release qualification checker now requires its referenced run to be a completed push run on the
  release tag that concluded successfully, so a run whose test jobs failed or were skipped no longer
  qualifies for publication. Regression coverage lives in `python/tests/test_qualified_release.py`.

## [0.10.22] - 2026-12-20

- Build artifacts for Cloudflare D1 from a UMF source (`CONTRACT-081`). `umf-prepare-d1`, `umf-prepare-d1-writes`
  and `umf-prepare-d1-migration` issue `umf.d1-read/1`, `umf.d1-write/1` and `umf.d1-migration/1`, and
  `umf_access.d1` installs, inspects and migrates a database without a compiler. The target covers a small subset:
  required string, Boolean and Decimal(8,2) Fields, one string Key, one owner Field, and ownership that the
  application enforces. Anything else is refused when the artifact is built.
- D1 migrations that rename or change columns accept the internal `_cf_` tables that D1 adds itself, such as
  `_cf_METADATA`. Artifacts from pre-release builds accept only `_cf_KV` and fail on such a database; prepare the
  migration again. Read and write artifacts are unchanged. Tested on SQLite and on Wrangler's local D1, not on
  managed D1.
- `umf-core` exposes `PreparedCoreRecordValues`: `prepare` validates a core 0.10.0 source document once against
  the built-in registry, and `evaluate` checks each record against it without revalidating the document, copying
  the source, or building a receipt, so bulk loaders pay per-record cost instead of per-record document validation.
  Results match `validate_core_record_values` minus its embedded `source`, key-for-key and error-for-error;
  identity and values cross the same owned-tree admission as the public API's copies, so duplicate keys and
  non-core numbers refuse identically. One difference is intentional and pinned by tests rather than closed: the
  public API validates the finished result together with the embedded source, while `evaluate` validates only the
  body, so a deeply nested source (the frozen `depthCase`, refused at `/source/x-deep` past `max_depth`) or a body
  plus source exceeding `max_values` is refused by the public API and accepted here. Requested for a bulk
  loader. (#238)
- The raw `umf-prepared-wasm` guest exposes the prepared evaluator for hosts that use WebAssembly without the
  JavaScript bindings. (#241)
- Core JSON number admission preserves finite binary64 values across the Rust, Python, Node and WASM paths.
  The validator preserves the accepted value and still refuses input that the target representation cannot
  carry exactly. (#244)
- Action manifests enforce their limits at the carrier frame. Key-tuple encoding reuses the validation already
  performed for the tuple. (#233, #256)
- Spark schema diagnostics identify the failing field or type, and Spark string collation handling follows the
  declared schema. DDD GraphQL and PostgreSQL projections again report unsupported content and invalid core
  pairings. (#243, #249, #256)
- Avro TableSpec projection qualifies decimal `precision`, `scale` and embedding `dimension` against the exact
  source numeric token instead of a binary64 reinterpretation (`CONTRACT-033`). A token that is only whole after
  rounding, such as `1.0000000000000000001`, negative zero, an underflowed exponent such as `1e-400`, and a
  magnitude past the safe-integer limit now block the projection with `TABLESPEC_AVRO_UNSUPPORTED` and retain the
  source unchanged instead of being silently interpreted. (#240)
- Avro TableSpec numeric qualifiers spelled with exponents project at their true value: the positive exponent shift
  applies before the safe-integer check, so `8.00e0` yields precision 8 and `1e3` and `2.5e2` project as 1000 and
  250, while a magnitude that becomes unsafe only after the shift, such as `1e16`, stays refused. (#240)
- JSON-LD context processing keeps the prefix rule of the selected mode for legacy IRI mappings: under JSON-LD 1.1
  a colon-free term acts as a compact IRI prefix only when its mapping ends in a general delimiter, and a
  blank-node identifier mapping stays literal because that retention belongs to JSON-LD 1.0. This mirrors the
  patched `jsonld` reference implementation, and the legacy IRI-mapping and prefix corpus expands per the selected
  processing mode instead of blocking. (#240)
- The SHACL engine checks every Core constraint-component list (`sh:in`, `sh:languageIn`, `sh:ignoredProperties`,
  `sh:and`, `sh:or`, `sh:xone`) before evaluation: each cell needs exactly one `rdf:first` and one `rdf:rest`,
  traversal must reach `rdf:nil` without a cycle or a literal cell, and `rdf:nil` must not carry list values. A
  malformed list blocks the whole run instead of yielding a conformance report, even when the constraint would
  never be evaluated, such as `sh:ignoredProperties` on an open shape; repeated identical triples collapse under
  RDF set semantics. (#240)
- Generalized RDF datasets with blank-node predicates project to JSON-LD in every processing mode and loss policy:
  the predicate becomes an `_:label` key and the report reaches `candidate` instead of `blocked`, mirroring the
  retired TypeScript engine. An edit of a generalized dataset whose post-edit validation reports
  `GENERALIZED_RDF_ENCODING` or `GENERALIZED_RDF_UNSUPPORTED` is refused with `GENERALIZED_RDF_EDIT` instead of
  yielding an edited dataset that carries those diagnostics. (#240)
- LinkML slot-value inspection refuses a slot whose base declaration is missing from the supplied global `slots`
  map, or a parent or mixin declaration it cannot find, with a `LINKML_SLOT_VALUES` diagnostic reading
  `Expected supplied declaration object` at the slot path. The result blocks instead of silently skipping the
  declaration and reporting resolved values. (#240)
- ODCS element rename reads the target element's name from `members.name`, so an element that carries its name
  under members receives a candidate rename proposal instead of an `ODCS_RENAME_NAME` block. Relationship endpoint
  lookups republish the reference report's own error diagnostics at the failing endpoint, and an empty reference or
  one over 4096 characters gets an explicit diagnostic, instead of one generic "Relationship endpoint did not
  resolve" message per unresolved pair. (#240)

## [0.10.21] - 2026-12-16

- Table deployment configuration accepts an operator list `toleratedGrantees` (`CONTRACT-081`): exact names of
  platform roles whose privileges on the installation's schema, tables and views the native checks ignore. Installs
  can then pass on a managed PostgreSQL platform that grants on every new object to its own roles. Any other
  unexpected grant is still refused, and a listed role that does not exist, or that an application role is or
  belongs to, refuses with `tolerated-grantee-invalid`. A tolerated role keeps whatever the platform granted it,
  including write. (#235)
- Table deployment configuration accepts an operator list `toleratedExtensions` (`CONTRACT-081`): exact names of
  extensions whose member functions the native checks accept although `PUBLIC` can execute them. Membership is read
  on every check, so an extension update needs no change of the list. `SECURITY DEFINER` members, other objects of
  the extension and every function outside it are still refused. (#235)
- **Operators:** the identity that creates a listed extension must never be passed as a checked person or batch
  principal (`person_roles`, `--person-role`, or the principal of a correspondence probe). A check refuses when a
  checked principal or configured role owns, or is a member of the owner of, a listed extension
  (`tolerated-extension-invalid`), one of its functions (`external-authority-present`) or a function in
  `toleratedFunctions` (`tolerated-function-invalid`). The login that runs the install may own the extension. (#235)
- The owner check of `toleratedFunctions` is stricter than in 0.10.20, which checked only the configured roles. A
  configuration that 0.10.20 accepted now refuses with `tolerated-function-invalid` when a checked person or batch
  principal owns a listed function or is a member of its owner. (#235)
- The `toleratedFunctions`, `toleratedGrantees` and `toleratedExtensions` lists of an existing installation can be
  changed with an explicit, approved migration that does nothing else (`umf.table-migration-options/0.8`,
  `CONTRACT-081`). It names the exact entries added and removed, proves each one as at install, and is recorded in
  the installation's history. Other migrations still refuse a changed list. Upgrade every tool that verifies the
  installation first: 0.10.20 and earlier refuse a history that contains such a change. (#232, #235)
- Avro documents are checked semantically again. Field defaults that do not conform to their type are reported,
  integers outside the exact range are reported with `AVRO_NUMERIC`, and defaults the bounded profile cannot decide
  with `AVRO_VALIDATOR_LIMIT`, instead of a general `SEMANTICS_UNCHECKED`. `avro.editNode` refuses unsafe and invalid
  edits again. (#230)
- `inspectArrowIpcLayout` no longer reports `bytesAccountedFor: true` for a capture whose framing failed. (#229)

## [0.10.20] - 2026-12-15

- Table deployment configuration accepts an explicit operator allow-list `toleratedFunctions`
  (`CONTRACT-081`, #201): exact `schema.function(argument types)` names whose PUBLIC `EXECUTE` the native
  privilege check accepts, so installs pass on platforms such as Databricks Lakebase that ship PUBLIC-executable
  grant helpers. It is part of the configuration digest, applies only to the function clause, and every entry
  must be a `plpgsql` function returning `event_trigger`, with no setting other than `search_path`, executable
  through `PUBLIC` and not owned by or reaching a configured role (including through role membership), else
  `tolerated-function-invalid`. The operator trusts the named function's body and owner. (#207)
- SHACL target selection follows `rdf:type` and `rdfs:subClassOf` for implicit class targets, keeps first-seen order,
  removes duplicate target classes, and rejects blank `sh:targetNode` values. The pinned SHACL/OWL engine is reused
  under default limits, and RDF exports no longer validate the same document twice. (#217)
- Action manifest construction names the failing row (`/rows/{ordinal}`, including `guard/version`) in refusals, and
  enforces `maxManifestBytes` before it expands or serializes rows. That refusal's code is now `PAP_LIMIT`,
  previously `LIMIT`. (#218)
- A PostgreSQL catalog capture with an inexact `serverVersion` is refused with `POSTGRESQL_CATALOG_INTEGER`,
  previously `POSTGRESQL_CATALOG_CAPTURE`. A column dimension written as any exact zero is read as scalar. (#221)
- `getPostgresqlDdlDeclarations` reports `blocked` instead of `observed` for an unrecognized parser or
  representation version and for invalid known AST fields. (#223)
- Bit128 carrier schema and model projections again refuse with `LIMIT` when the whole result exceeds the JSON
  text bound. (#225)
- Explicit YAML 1.1 reads underscored floats such as `1_000.000_001` as numbers. A dashboard filter target that is
  not a dataset is refused with `DASHBOARD_REFERENCE`. (#226)
- Delta log inspection reports of the size `CONTRACT-018` requires now pass the wire layer. Delta DDL refuses invalid
  `delta.targetFileSize` and codec properties. An empty interval on a one-bit signed integer, such as an exclusive
  minimum with a maximum of zero, is refused. (#227)
- Test files that had been skipped run again, and nightly test failures were fixed, with no change to the
  product. (#216, #219, #220, #222, #224)

## [0.10.19] - 2026-12-12

- `@documentdrivendx/umf-core` now runs in Node and Bun on Windows x64 and ARM64. It automatically uses the
  bundled WebAssembly engine for document validation and portable SDK operations, including the
  `loader-contract` and `runtime/wasm` entry points. Windows gets no native Node addon, Python wheels, or
  CLI binary from this release. `createPostgresqlSqlEngine()` reports `WASM_CAPABILITY_UNAVAILABLE` on Windows.
  Linux and Apple silicon Macs still use the native addon. Intel Macs are unsupported. (#212)
- One engine can check many documents with the same registry faster. It reuses compiled registry and schema
  work within fixed limits, preserving validation results when it has to recompute. (#214)
- Fixed the npm `loader-contract` import in Node and Bun. The WebAssembly SDK now uses `UmfError` for action
  and record-type errors, returns plain objects for parsed Access dates and times, and returns a `Buffer`
  when writing Protobuf descriptor sets in Node and Bun. (#212)
- Concurrent Access requests to reserve the same generation context now wait up to 30 seconds, so one
  reservation can finish before the next checks the journal. (#213)
- Deploy approved PostgreSQL migrations without installing the compiler. The standalone
  `umf-migration-runtime` wheel is attached to the GitHub Release. It verifies the plan and bundle digests
  before applying `umf.prepared-table-migrations/2`, requires old `/1` artifacts to be prepared again, and
  preserves the source file digest for replay. (#196)
- The `umf.transform` 0.2.0 schema accepts the compiler's `role` and `layer` aliases for `stage`, a top-level
  `tableName`, stage-level survivorship rules, `source.mode`, and `ingestion.orderBy`. Explicit `stage` takes
  precedence over `role`, then `layer`. `output.tableName` takes precedence over the top-level name. The contract is now `CONTRACT-086`. (#206)
- Security policy comparisons use typed values and apply the configured actions to ownership changes. Disclosure,
  query, and write checks enforce their documented work and text limits. Protection functions support range buckets
  and calendar-date truncation, require explicit decimal precision and scale, and identify the affected fields in
  diagnostics. Identity transport preserves endpoint dependencies in nested associations. Disclosure callers may need
  smaller batches for columns with allowed values. (#211)

## [0.10.18] - 2026-12-09

- Portable transactional action profiles (`umf.actions.insert/1`, `umf.actions.read/1`, `umf.actions.patch/1`,
  `umf.actions.merge/1`) and typed Rust serde IR (#204): added `CONTRACT-914`–`917`, Draft 2020-12 schemas
  (`insert`, `read`, `patch`, `merge`), backward-compatible `tx/2` & `sets/1` updates (`expect.on_unmet: report`,
  `not`/`is_null`/`not_null`/`exists` predicates, composite-key `cursor`/`last`, fixture `records`/`reads`),
  typed Rust IR in `umf_codegen::actions::ir`, extended validators/admission in `umf_codegen::actions::tx_v2`,
  and canonical conformance fixtures (`insert-and-merge`, `read-and-exists`, `json-patch`).
- `umf.transform` `0.2.0` (`CONTRACT-086`): documents and validates the members the `umf-transform` compiler
  already read through `additionalProperties`. Module scope gains optional `nodeId`, `baseTable`, `baseAlias`,
  `joins` (`table`, `alias`, `joinType`, `on`; `on` is required unless `joinType` is `CROSS`), `where`, `groupBy`,
  `columns`, `materialization` and `foreignKeys`, and `source` gains `relation`, `orderBy` and `external`. Module
  scope also gains `legacyTableSpec`, where `umf-transform migrate-tablespec` retains TableSpec `domain_type`
  annotations it cannot map to core `semanticTypes`. Element scope gains `sourceColumn` and a bare `expression`, either of which now satisfies the element
  payload's required-member rule. Additive: a `0.1.0` payload validates under `0.2.0` unless it used one of these
  names with another shape or at the other scope.

## [0.10.17] - 2026-12-08

- Declarative medallion transform and data-quality extension specs (#197): added Draft 2020-12 extension
  packages `umf.transform` `0.1.0` (`CONTRACT-086`, `spec/extensions/transform/`) and `umf.quality` `0.1.0`
  (`CONTRACT-085`, `spec/extensions/quality/`) with registry and schema validation tests, paired with the
  runtime implementation workspace in `DocumentDrivenDX/umf-transform`; cross-referenced `CONTRACT-030`
  (`umf.tablespec`) as the legacy TableSpec v1.0 bridge.
- Refreshed generated metamodel and action-plan identity digests for release qualification.
- Transactional actions v2, bounded set effects, and transactional `emit` (#199, refs #198): added proposed
  contracts `CONTRACT-911` (`umf.actions.tx/2`), `CONTRACT-912` (`umf.actions.sets/1`), and `CONTRACT-913`
  (`umf.actions.emit/1`); additive Draft 2020-12 schemas under `spec/extensions/actions/` (`tx-v2`, `sets`,
  `emit`, `fixture-tx-v2`); language-neutral conformance fixtures under `fixtures/actions-tx/` (`submit-week`,
  `horizon-and-binding`, `sets-index-and-limits`, `emit-rollback`); portable Rust validation and reference
  conformance tests in `umf_codegen::actions::tx_v2` (compatible with `--no-default-features`); and Python
  schema/fixture validation tests (`python/tests/test_actions_tx_v2.py`).
- Python gains `umf.workflow`: `inspect_workflow`, `compile_workflow` and `parse_elapsed_duration` (and
  `create_workflow_engine`) over the Rust core, with the Node and WASM result shapes. Closes #190.
- The pure workflow decision functions now reach every binding: admission, run state, guards and branches, set
  steps, effect intent, replay and retry admission, effect outcomes, wait registration and resolution (including
  the correlated profile), suppression writes and evidence assessment (13 functions). They are JSON-in/JSON-out
  functions of explicit state through `umf-core-wire::workflow_binding`, exposed as `umf.workflow`
  (`admit_workflow`, `prepare_workflow_effect`, ...), `createWorkflowEngine()` in the Node addon and the browser
  WASM package, and matching top-level Node exports. Guards are decided once when an intent or wait is prepared;
  later calls take the durable intent or registration, and the effect await window and wait registration are
  replayed from an observation or call log. The core gains `DurableIntent`, `resume_effect`, `resume_wait`,
  `EffectAwait::deadline` and `WaitRegistration::correlation_key` for this, and `workflow::duration` is public.
  Request shapes are closed and finding paths point into the request. Rust, Python, the Node addon and Chromium
  run the same 165 decision vectors (`crates/umf-core/tests/fixtures/workflow/decisions.json`).
  `prepare_intervention` was Rust-only at this point; the follow-ups below expose it.
- `PreparedWorkflow.effectRevisions` is typed `list[list[str]]` in Python (it decoded as lists, not tuples).
- Decision-function binding changes first released in 0.10.17:
  - Run-state workflows: findings for run-state values at effect and wait steps now point into the request's `record`
    member (`/record/attempts`, `/current/record/attempts`), not at a `/runState/...` path that does not exist in the
    request. `record` is documented as the merged snapshot for such workflows.
  - `observeWorkflowEffect` now takes and verifies the intent's `enrollment` (a different version or digest is a `PIN`
    finding); the member is required, so existing callers add it. The core's `resume_effect` takes the enrollment too.
  - A resumed wait refuses a stored key whose type differs from the declared event `keyType` (`KEY` at
    `/registration/key`) instead of never matching.
  - Digest names: an enrollment pins the source digest, named `sourceDigest` in pins and in `retainedVersions`, which
    carry no other digest. `definitionDigest` keeps the one meaning it had in released versions: the lowered digest in
    compile results (also returned as `loweredDigest`, the unambiguous spelling) and in evidence. A pin that carries
    `definitionDigest` is a `REQUEST` finding that says so, and a pin built from compile's lowered digest is a `PIN`
    finding. Compatibility: this follow-up changes only members that had not shipped in a release (the enrollment pin
    and retained-version digest members, and the functions and record shapes below); compile results and evidence
    keep every released member and value. Consumers of an earlier unreleased build must rename a stored pin's
    `definitionDigest` to `sourceDigest` (the value is the same).
  - Durable records carry `format` (`umf.workflow.intent/1`, `umf.workflow.wait-registration/1`,
    `umf.workflow.intervention/1`) and an integrity `digest`; `prepareWorkflowEffect` returns the intent as `durable`
    (the flat members remain), and `compareWorkflowEffect`'s `original` and `resolveWorkflowWait`'s `registration`
    now require both (`FORMAT` and `INTEGRITY` findings; `compareWorkflowEffect` and `compareWorkflowIntervention` decode the stored `original` first). Records stored from the earlier unreleased build lack them
    and are refused: re-prepare the intent or registration.
  - New functions in every binding: `prepareWorkflowIntervention` and `compareWorkflowIntervention` (operator cancel
    and queued-only repin, with the target version passed as source text, and idempotent replay versus conflict) and
    `checkWorkflowEffectOutcome` (type-check a reported outcome, including an unawaited effect's). Compile results gain
    `steps` (kind, ordinary successors, exit disposition) so hosts need not parse `loweredSource`.
  - An `acceptance` observation under an `accepted`-mode effect is a finding at `/observations/N/kind`; `EVENT_ID` names
    the event (`/calls/N/events/M/id`); `initialWorkflowRunState` rejects any request member. The guide documents
    sending only the latest wait call instead of the whole log.
  - `checkWorkflowEffectOutcome` refuses the engine-timeout outcome like `observeWorkflowEffect` (`OUTCOME` at `/outcome`); a cancel for a
    definition that does not declare it is an `INTERVENTION` finding at `/target` (it was at the request root). Python's
    `WorkflowEnrollment.sourceDigest` is required, as in both `.d.ts` files.
  - Rust API, breaking for crate users: `EffectInvocation::outcome_destination` is now private; a host-reported outcome goes through
    `reported_destination`, which refuses the engine timeout. The public field `Enrollment.definition_digest` is renamed `source_digest` (struct literals and field reads must change), and
    a pin carrying the lowered digest is a `PIN` finding that says so.
  - The Chromium vectors (`bun scripts/workflow-browser.ts`) run only in the nightly `Browser suites` step of CI, not on
    pull requests; run them locally when a change touches the workflow bindings.
  - New required members, for callers of #193's build: `observeWorkflowEffect` `enrollment`, `original.format`/`digest` on
    `compareWorkflowEffect`, `registration.format`/`digest` on `resolveWorkflowWait`, and an empty `initialWorkflowRunState` request.
  - The shared vectors grow from 165 to 239 decision vectors (the file has 247 cases including 8 compile checks; this
    follow-up adds 15 net, some replacing renamed ones), including `integer-key.json`; the duplicate
    `interface WaitEvent` in both `index.d.ts` files is merged.

## [0.10.15] - 2026-11-30

- The Rust crates of 0.10.14 reach crates.io. 0.10.14 was published to PyPI only: its packaged `umf-core`
  depended on the `umf-json-ld*` and `umf-oxttl` fork crates published at 0.10.11, which lack the JSON-LD
  and Turtle changes UMF builds with, and did not compile.
- New fork versions carry those changes: `umf-json-ld`, `umf-json-ld-core`, `umf-json-ld-syntax`,
  `umf-json-ld-expansion`, `umf-json-ld-compaction`, `umf-json-ld-context-processing` and
  `umf-json-ld-serialization` 0.21.5, `umf-linked-data` 0.1.3 and `umf-oxttl` 0.2.6. The published crates
  now use the crates.io `oxrdf` and `xsd-types`, as UMF's own build does, instead of `umf-oxrdf` and
  `umf-xsd-types`. `crates/umf-core/vendor/VENDOR-NOTES.md` lists every patch.
- The release publishes each fork version in `FORKS` (`scripts/registry/workspace-crates.py`) that is not yet
  on crates.io, and refuses a published fork version whose source or dependencies differ. The new
  `registry-crates` CI job packages and builds the release crates on every pull request.

## [0.10.14] - 2026-11-30

- Core 0.10.0 gains the `json` scalar family (one arbitrary JSON value, literal `{json: ...}`) and the `set`
  cardinality (distinct items, no order meaning, literal `{array: [...]}`); see CONTRACT-084.
- `umf.tables` (CONTRACT-081) maps `json` to `jsonb` and array/set Fields to `{kind:"array",element}` columns
  such as `text[]`, and adds GIN indexes, per-field btree directions and partial indexes (`where`).
- `umf-codegen` lets a host register its own extension beside `umf.tables`
  (`CodegenResources::register_host_extension`, `*_with_host` inspection, compile and verify); deployment
  configuration `independentExtensions` names host extensions that do not change the generated DDL.
- `umf.tables` adds `float8` columns, table `fillfactor`, and identity columns on tables that allow
  inserts; `umf-codegen` builds without the embedded adapters (`default-features = false`).

## [0.10.13]

- Add portable workflow declarations with exact elapsed durations, typed run
  state, effect outcomes, and correlated waits. Consumers own execution.
- Publish the Python packages, Rust release crates, and npm SDK using Trusted
  Publishing. The npm SDK includes native addons for Linux x64, Linux arm64,
  and macOS arm64.

## [0.10.12] - 2026-11-12

- `umf-access` joins the unified release line: it now has the release version and depends on
  `umf-core>=0.10.12,<0.11` (it was `0.1.0.dev10`, pinned to an older core). It will be published to PyPI
  from the release workflow together with `umf-core` and `umf-codegen`.
- Releases run from GitHub Actions only: `release.yml` tests, builds wheels, sdists, SDK and CLI archives for
  Linux x86_64, Linux aarch64 and macOS arm64, smoke tests them in fresh environments, and publishes to PyPI
  with trusted publishing. Linux aarch64 is new in this release.
- Linux SDK/CLI/wheels are built in a manylinux_2_34 container.
- `scripts/set-version.py` moves all manifests to one version; `scripts/check-release-versions.py` gained
  `--access` and `--tag`.
- The microsite is built from source by `pages.yml` and stamped with the version; the README quickstart is
  executed in CI.
- Removed process material from the tree: committed evidence, receipts, built site output, release ceremony
  workflows, test plans and build plans (all remain in git history).

## [0.10.11] - 2026-11-11

- The Rust port is complete. Rust owns Lakeview dashboard projection, bulk action coordination and the
  remaining public SDK semantics; the browser runs the same code through WebAssembly. TypeScript provides
  host wrappers over the native Node/Bun addon and the browser WASM module.
- The pack generator produces SQL DDL, ORM models and CRUD actions from supported pack inputs. Keyless tables
  report the missing key and keep their DDL.
- Smithy preserves exact numeric tokens and refuses native assembly or export when an unknown dependency
  descriptor member would be lost.
- Assets: source, CLI archives and SDK archives for macOS arm64 and Linux x86_64, `umf-core` and
  `umf-codegen` wheels and sdists on the GitHub Release (PyPI: `umf-core` and `umf-codegen` 0.10.11).
- Known issues: 144 Bun test files fail after the Rust port and are quarantined in
  `scripts/known-failures.txt`; see that file for the reasons.

## [0.10.10] - 2026-11-11

- Fixed the default `@umf/core/runtime/wasm` initializer when Node resolves the packaged WASM module to a
  local file: the Node entry reads the file and initializes WASM from its bytes.

## [0.10.9] - 2026-11-10

- First release of the Rust engine, native CLI, Python packages, Node/Bun SDK and browser WASM runtime as one
  version cohort; pack generator for SQL DDL, SQLAlchemy models and CRUD actions.

## [0.10.8] - 2026-11-03

- Core and Codegen 0.10.8 (Python wheels, SDK, CLI, source) as one coupled release.

## [0.10.7] - 2026-11-04

- The pack generator is a public API in every host: `generatePackTools(request)` in `@umf/core`,
  `umf.generate_pack_tools(request)` / `umf_codegen.generate_pack_tools(request)` in Python, and
  `umf codegen pack-tools` in the CLI. A complete `umf.pack-tools/1` request produces PostgreSQL DDL,
  SQLAlchemy models, Python CRUD operations and a source companion.
- Corrected explicit Saga registry dispatch; aligned inventory UPDATE-column grants with deployment grants.
- The Python generator packages the complete ten-resource canonical inventory and verifies its hashes at build
  time and at runtime.

## Earlier

- 0.10.0 to 0.10.6: Rust workspace, native adapters, SDK and Python support, Actions and Saga vocabularies,
  unified generated Python access. UMF 0.10.0 is the current document and core format.
- SDK 0.3 to 0.5.x: browser-compatible TypeScript library, adapters (JSON Schema, Protobuf, Avro, Arrow,
  Parquet, OpenAPI, SQL), and the documentation microsite.
