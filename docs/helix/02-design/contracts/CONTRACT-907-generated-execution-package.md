---
ddx:
  id: CONTRACT-907
  type: contract
  activity: design
  authoring:
    home: repo
  links:
    - id: FEAT-033
      kind: informed_by
    - id: ADR-004
      kind: informed_by
    - id: ADR-006
      kind: informed_by
    - id: CONTRACT-067
      kind: informed_by
    - id: CONTRACT-071
      kind: informed_by
    - id: CONTRACT-079
      kind: informed_by
    - id: CONTRACT-081
      kind: informed_by
  schemas:
    - id: umf.generated-execution-manifest
      version: "1"
      title: Generated execution manifest envelope
      path: docs/helix/02-design/contracts/generated-execution-manifest.schema.json
      schemaFormat: json-schema
    - id: umf.generated-native-table-source
      version: "1"
      title: Build-verified native table source projection
      path: docs/helix/02-design/contracts/generated-native-table-source.schema.json
      schemaFormat: json-schema
    - id: umf.generated-native-table-source
      version: "2"
      title: Verified native table and column projection for generated reads
      path: docs/helix/02-design/contracts/generated-native-table-source-v2.schema.json
      schemaFormat: json-schema
    - id: umf.generated-native-table-source
      version: "3"
      title: Verified native relationship and Key/Foreign Key projection for generated joins
      path: docs/helix/02-design/contracts/generated-native-table-source-v3.schema.json
      schemaFormat: json-schema
    - id: weft.generated-read-algebra
      version: "1"
      title: Issued schema-specific read fragments
      path: docs/helix/02-design/contracts/generated-read-algebra.schema.json
      schemaFormat: json-schema
    - id: weft.generated-read-algebra
      version: "2"
      title: Issued Boolean and terminal read fragments
      path: docs/helix/02-design/contracts/generated-read-algebra-v2.schema.json
      schemaFormat: json-schema
    - id: weft.generated-read-algebra
      version: "3"
      title: Issued server-guarded composed read fragments
      path: docs/helix/02-design/contracts/generated-read-algebra-v3.schema.json
      schemaFormat: json-schema
    - id: weft.generated-read-algebra
      version: "4"
      title: Issued primary-Key request batch fragments
      path: docs/helix/02-design/contracts/generated-read-algebra-v4.schema.json
      schemaFormat: json-schema
    - id: weft.generated-read-algebra
      version: "5"
      title: Candidate issuer fragments for forward connections
      path: docs/helix/02-design/contracts/generated-read-algebra-v5.schema.json
      schemaFormat: json-schema
    - id: weft.generated-read-algebra
      version: "8"
      title: Issued owner-qualified required-inner-join read algebra
      path: docs/helix/02-design/contracts/generated-read-algebra-v8.schema.json
      schemaFormat: json-schema
      origin: Weft CONTRACT-018 docs/helix/02-design/contracts/CONTRACT-018-generated-execution-artifact.md
      sha256: 2b41e67e7fb2727d04c1a3d34da8c24c42bec26228caa1c261da024781720f83
    - id: umf.generated-read-call
      version: "2"
      title: Boolean read call and terminal envelope
      path: docs/helix/02-design/contracts/generated-read-call-v2.schema.json
      schemaFormat: json-schema
    - id: umf.generated-read-call
      version: "3"
      title: Owner-qualified required-inner-join read call
      path: docs/helix/02-design/contracts/generated-read-call-v3.schema.json
      schemaFormat: json-schema
    - id: umf.generated-read-result
      version: "2"
      title: Positional row and scalar terminal result envelope
      path: docs/helix/02-design/contracts/generated-read-result-v2.schema.json
      schemaFormat: json-schema
    - id: umf.generated-read-result
      version: "3"
      title: Owner-qualified joined read result frame
      path: docs/helix/02-design/contracts/generated-read-result-v3.schema.json
      schemaFormat: json-schema
---

# CONTRACT-907: Compiler-free generated execution package

**Contract ID:** CONTRACT-907  
**Type:** build artifact and Python library boundary  
**Version:** `umf.generated-execution/1`

## Purpose

Package a typed UMF access API and Weft-generated execution programs so ordinary
application deployment and calls need no UMF/Weft compiler, generator or remote
compiler service. Preserve all currently supported composed query methods and
their refusal boundaries. If UMF first becomes available at runtime, an explicitly
selected upload/authoring capability may compile it separately and readmit
verified output. That optional workflow is not a prerequisite for ordinary
generated execution or a fallback from it.

## Scope and Boundaries

UMF owns exact source/model identity, generated typed Python API, package
inventory, artifact verification, exact codecs and native session/lifecycle
execution. Weft Rust owns SQL and generated execution-fragment semantics. A
host supplies trusted build references, native resources and current identity;
the artifact grants no authority. The new executor is mechanical standard-library
Python; it is neither a second semantic compiler nor a Rust runtime wheel.

## Normative Surface

### Build and artifact

Build tooling takes exact original UMF JSON bytes, selected modules/records,
target profile and binding, plus Weft `weft.generated-query-program/1` and later
closed-fragment pre-artifacts. It emits the existing typed client shape and one
`weft.generated-execution/1` manifest. The [manifest envelope
schema](generated-execution-manifest.schema.json) fixes its structural keys. The
final manifest has required keys
`version`, `artifactId`, `artifactDigest`, `source`, `generator`, `executor`,
`target`, `algebra`, `programs`, `inventory`, `provenance`. The exact nested field
names, digest preimages and ABI compatibility are the Weft G0 artifact contract;
UMF MUST verify each before writing an installable package. No generated package
contains executable UMF source or a compiler callback.

`source` binds exact source UTF-8 SHA-256, document ID, core version, module IDs
and original bundle input digest. `bundleInputDigest` is SHA-256 over the final
manifest serializer's canonical JSON for the full exact input
`umf.table-deployment/0.1` bundle, including its existing `bundleDigest` member.
It is distinct from the bundle's own body digest. `generator` binds exact UMF/Weft distribution,
version, source/build digest and ABI. `target` binds the native ID/profile/version
and physical binding digest. `target.bindingDigest` is SHA-256 over the final
manifest serializer's canonical JSON of the full exact Weft physical binding,
including source pins, native lifecycle pins and every table/column mapping;
the writer recomputes it and refuses a supplied mismatch. `inventory` hashes
every generated file. A trusted
external build receipt binds the manifest payload and file inventory; its
installation reference is supplied independently by the host, never trusted from
the manifest itself. The build writer is atomic; check mode is non-writing and
fails on any byte/hash drift. Original source bytes remain recoverable as before.
The writer first invokes original-source deployment verification itself and
produces an unsigned payload plus `payloadDigest`. Finalization requires an
externally verified receipt with matching payload digest, file inventory,
issuer and build ID; absent or mismatched receipt facts cannot produce an
installable final manifest. It records the receipt digest and then computes
`artifactDigest` over the final manifest without that member. Receipt signing
and host trust-store validation are external to the writer.
The build call accepts an explicit stable `artifactId`, exact
`GeneratorBuildFacts` (UMF/Weft distribution, version and source digest), a
`TargetBinding` (ID, profile, version, physical binding digest), and a map from
declared operation IDs to exact Rust export bytes. The trusted build invokes
the Weft Rust exporter against its verified original source and binding, or
re-exports and byte-compares every supplied export before signing. Structural
parsing of caller-supplied export bytes cannot prove that executable readiness
was Rust-issued. It derives document ID,
core version, selected module IDs and native operation inventory from the
verified original source. For the first fixed-query cut, `algebra` is exactly
`{}` and each export path is
`programs/<full-sha256-of-operation-id-utf8>.json`; operation names are never
used as path segments. Missing build facts or exports refuse; the writer does
not default them. It hashes the full verifier-returned deployment bundle,
including `bundleDigest`, for `source.bundleInputDigest` after verifying that
the input is canonically equivalent. The Weft Python build binding forwards
Rust `PreparedQuery.export_generated_program_json()` mechanically; Python
does not recreate Weft's export semantics.

The first generated package slice MAY bind one fixed declared query through
Weft's exported sealed `PreparedQuery.program_json()` plus its complete original
parameter declarations and generated exact codec instructions. It claims only
that declared-query profile. The package MUST NOT claim the composed DSL,
mutation, bulk, search or Relay profile until each has generated coverage and
native evidence. The complete delivery target covers current
`Query`/`Joined`/`Grouped`/search method shapes, including filters, joins,
related reads, grouping/having, selection, ordering, paging, search, actions,
batch and recovery. Applications need no manual query capture, decorators or
alternate generic compiler.

In the first ABI minor, `manifest.programs` is an exact map from declared
operation ID to `{kind:"query",programPath:"programs/<build-issued-name>.json"}`.
The descriptor contains no SQL, independent digest or readiness assertion.
`programPath` resolves to one inventoried canonical
`weft.generated-query-program/1` file. Admission checks the map key against
export `source.operation` and the native operation inventory, and checks export
`source.module`, `source.modelSha256`, `target.id` and `target.modelSha256`
against the admitted projection and final manifest. It verifies the export's
`programDigest` over its canonical embedded `program`. The Rust export's
`readiness:"export-only"` permits inspection but not binding; only a later
Rust-issued `readiness:"weft.fixed-query-executable/1"` can enable fixed-query
binding after four-opcode codec differential parity. Native deployment
qualification remains a separate gate before claiming a PostgreSQL profile.
The build wrapper cannot promote an
export-only program by editing its descriptor.

### Ordinary composed reads

The current `umf_access.dsl.Query` implementation is restricted to trusted
catalog capture by `require_capture()`. That is an implementation limit, not
the required ordinary API: the PRD owner clarification, CONTRACT-067/071/079
and FEAT-033 require applications to compose generated model expressions at
runtime without decorators or a manually enumerated catalog. The captured
catalog remains an optional authoring profile. It does not qualify the
ordinary generated ORM by itself.

The first additive composition profile has
`manifest.algebra={"profile":"weft.generated-read-algebra/1",
"algebraPath":"algebra/read.json"}`. The path is inventoried and covered by
the independent receipt. Its Rust-issued file has exact top-level keys
`version`, `readiness`, `source`, `target`, `roots`: version is
`weft.generated-read-algebra/1`, executable readiness is
`weft.generated-read-executable/1`, source contains exactly `modelSha256` and
`module`, and target contains exactly `id`, `modelSha256` and
`bindingDigest`. The binding digest is the SHA-256 of the canonical full Weft
binding and must equal the manifest and admitted `TargetBinding` digest. These pins must
join the admitted manifest, binding and native source. Unknown fields refuse.
The `programs` member remains required and may be empty only when this
inventoried algebra profile is present; algebra `{}` still requires at least
one declared query. No dummy declared operation is manufactured for an
ordinary model read.

Each `roots` key is a canonical escaped pair of the raw module and Record IDs:
escape each component by replacing `~` with `~0` and `/` with `~1`, then join
the two escaped components with one `/`. The UMF core ID schema permits both
characters, so a raw slash join is ambiguous. Admission decodes and re-encodes
each key, then checks equality with the exact raw `module` and `record` values.
The value has exactly
`module`, `record`, `fromSql`, `defaultSelection`, `fields`, `predicates`,
`orders`, `keyTieOrder`, `maxRows`, `obligations`, `nativeReadGuard`. The
`fields` map uses the same escaped pair for Field identity; each value contains
exact `sourceField:{module,element}`, `selectSql` and the existing Weft `output`
descriptor. Admission checks each key against its raw `sourceField` and
original Record membership. The `predicates` map
is keyed by build-issued opaque ID; each entry has `fieldId`, `operator`,
`sql`, `arity`, and `codec` when arity is one. First-slice operators are
`eq|ne|lt|le|gt|ge|is-null|is-not-null`; arity one SQL has exactly one
DB-API `%s` bind and uses `weft.query-codec-instructions/1`, while arity zero
has no bind or codec. Each `orders` entry has `fieldId`, `direction`, `nulls`
and issued `sql`; `keyTieOrder` is an ordered list of issued order IDs.
The PostgreSQL 18 lowerer may issue the exact `COLLATE pg_catalog."C"`
suffix on text columns and an exact carrier-specific `::pg_catalog` bind cast.
The verifier admits those closed variants only when the source native type,
issued output carrier and codec agree; it does not accept arbitrary SQL
expressions. String substitutions may not rewrite quoted identifiers when
deriving bind placeholders or null predicates; each predicate variant is
lowered independently or transformed through parsed tokens. The same
DB-API transport applies to every issued fragment: literal percent signs in
quoted native identifiers are escaped for `%s` execution, while catalog joins
compare their decoded original identifier bytes. Mixed raw-SQL and DB-API
fragments refuse.
Cross-module Record members keep their original Field module in every field
key, projection, predicate and order reference. Weft resolves them through
original Record membership and the exact physical column binding; unmapped or
ambiguous members refuse. The current `umf.table-lifecycle/0.1` native table
admission requires every physical column Field to belong to the owning module,
so this first native `/2` profile refuses a cross-module table column; the
qualified identity and result format retain its meaning for a later explicitly
qualified profile. `fromSql` is an issued `FROM` clause for this root and may not contain an
unfilled identifier. No fragment accepts caller SQL or a caller-provided
identifier/operator. [The structural schema](generated-read-algebra.schema.json)
is only an envelope; the verifier additionally checks canonical identity encoding, joins, placeholder
counts, exact codec/field semantics and SQL grammar against the issuer profile.

Composed reads require a versioned `umf.native-table-source/2` projection at
the existing inventoried native source path. Its top-level members remain
`version`, `bundleDigest`, `sourceDigest`, `configurationDigest`,
`configuration`, `expectedCatalog`, `operations`; `/1` remains admitted for the
fixed-query path. The `/2` catalog retains `tables` and `checks`, with each
table projected from the verified deployment as exactly
`{id,name,record:{module,element},columns:[{name,field:{module,element},nativeType}]}`.
`nativeType` preserves the complete source TableColumn native type from the
closed PostgreSQL 18 table profile; the projection does not infer it from the
Weft carrier. Its numerical operands retain their original source values;
the original deployment verifier, not a new projection rule, owns their
semantic range.
Checks retain `{id}`. The build issuer validates that each projected table,
Record reference, column and Field reference came from the verified deployment
and original source; duplicate table or column identities refuse. At runtime
the verifier joins the algebra module to the native configuration module, each
root raw Record to exactly one catalog table, the root `FROM` schema and table
to the native configuration schema and table name, and every issued direct
column fragment and `sourceField` to that table's projected column mapping.
It refuses a missing or ambiguous mapping before opening a database lease.
The `/2` projection and algebra file are both covered by the inventory and
independent receipt.

The additive composed-read profile requires executor ABI major 1 with
`minMinor=maxMinor=1`. Fixed-query-only artifacts retain `0..0`. Candidate
`umf-access-generated-executor 0.1.0a2` supports minors 0 and 1 and admits an
artifact only when its declared interval intersects those supported minors;
nonempty algebra additionally requires minor 1, while a fixed-only manifest
requires minor 0. The immutable `0.1.0a1` executor supports minor 0 only and
must refuse a minor-1 algebra artifact. The manifest's package ID is
`umf-access-generated-executor`; package versions are separately locked by the
host cohort, not inferred from the artifact ABI.

The first generated client call is exactly
`{version:"umf.generated-read-call/1",root:{module,record},selection:null|[qualifiedFieldId],
filters:[{predicateId,values:[]} | {predicateId,values:[taggedValue]}],
orders:[orderId],limit:int,terminal:"all"}`.
Generated schema-specific Python classes create those IDs from typed model
attributes. The runtime still validates every ID against the admitted issued
maps. It mechanically assembles `SELECT` plus issued `selectSql` fragments,
the issued `fromSql`, an `AND` list of issued predicate SQL, issued order SQL
followed by missing `keyTieOrder` entries, and `LIMIT %s`. It binds predicate
values in traversal order with the issued codecs, then the bounded limit
(`1..min(1000,maxRows)`). `selection:null` uses `defaultSelection`; an explicit
selection has one to eight fields. The first profile admits at most 64 flat
conjunctive predicates and 16 order entries, with an 8 MiB assembled SQL
ceiling; over-limit calls refuse before a lease. It admits `all` only. A
separate description statement selects the same issued
columns from the issued root under `WHERE FALSE` with no bind values; its live
PostgreSQL OIDs and names are checked before row decoding. The bound result
retains issued obligations, `nativeReadGuard`, output descriptors and
an ordered result shape. This fixed assembly grammar is not a
schema resolver, SQL parser or fallback lowerer.

The additive Python API is `GeneratedReadFilter(predicate_id, values)` and
`GeneratedReadCall(module, record, selection, filters, orders, limit,
terminal="all")`, both immutable and snapshotting caller values.
`GeneratedExecutor.bind_read(call, scope) -> BoundReadProgram` is separate from
fixed `GeneratedCall`/`bind`. `BoundReadProgram` carries main SQL/ordered bind
values, separate description SQL/description bind values, issued outputs,
native guard, obligations, source/target digests and canonical bound program
bytes. The first profile's description bind values are empty. Composed native
execution uses a separate `umf.access/2` request/admission path and the same
verifier-issued executor identity, live head/policy/principal/correspondence,
OID and result-envelope checks. `/1` is neither reinterpreted nor auto-upgraded.

The first ordinary client is a generated, typed Record facade bound to an
admitted `GeneratedClient`, not an interface that asks callers for opaque IDs.
It presents the familiar `Record.c` and `Record.objects` names. Stage-one
Pydantic Record classes and their capture-only managers remain available for
trusted catalog authoring; the stage-two runtime facade is per client so
concurrent app/request bindings cannot mutate a process-global class manager.
Each generated runtime Column retains the existing `Record,T` owner/value
typing in an immutable issued-column value; it does not call the capture-only
`Column` methods. It supports `==`, `!=`, `<`, `<=`, `>`, `>=`, `is_null()`, `is_not_null()`,
`asc()` and `desc()` in this profile. The immutable runtime Query retains
`filter(*Predicate[Record])`/`where`, `select` overloads for one to eight
columns, `order_by(*Ordering[Record])`, `limit(int)`, and `all()`; `all()`
returns an inert typed terminal as the existing DSL does. Public
`GeneratedClient.run(terminal)` is the explicit asynchronous effect boundary;
it accepts no caller-supplied native identity, Batten actor or execution scope.
Host composition injects a trusted read callback that derives the current
actor and host-issued scope at ingress and translates the actor to a checked
native `SessionIdentity` before invoking the internal native binding. The
generated facade emits exact raw Record/Field references and the
issuer's opaque predicate/order IDs; it preserves original `Record.members`
order for default selection and qualified selected columns for result decoding.
With no explicit `limit`, it uses the admitted root's `maxRows` (1000 in the
first profile); `limit(n)` is checked before a lease. The client checks every
positional result column against its qualified generated Field reference and
decodes only the issued carrier/tag pair. Default selection constructs the
original typed row model through its exact `UMF_FIELDS` attribute map;
explicit `select` constructs the typed tuple in requested order. It refuses
missing, duplicate or extra qualified fields rather than indexing by bare
element ID.
The client compares embedded source, target binding and algebra file digests
with its admitted executor before exposing a manager. Concrete typed Python
comparison values are mechanically wrapped according to the issued codec's
wrapper key, then validated by that codec. Wrapping accepts only exact Python
`bool`, `str`, `int` (excluding `bool`), `Decimal`, or `float` for the
corresponding carrier; it never stringifies an arbitrary object or infers a
different carrier. Column, Predicate, Query and terminal truth testing raises,
so Python `and` cannot silently omit a predicate. `None` comparison is not
rewritten into a null predicate; use issued `is_null()`/`is_not_null()`.
Symbolic `Param` and existing
methods outside this first issued algebra refuse before a native lease; no
runtime UMF/Weft compiler or unissued SQL operation is invoked.

The native composed-read entrypoint is separate:
`GeneratedNativeTableBinding.execute_read(call: GeneratedReadCall, *,
identity: SessionIdentity, scope: ExecutionScope) -> dict[str, object]`.
An eventual transport adapter for `/2` accepts exactly
`{contract:"umf.access/2",schema:<admitted source digest>,kind:"generated-read",
module:<admitted module>,call:<canonical generated-read call>}` and constructs
the immutable call; trusted identity and scope are supplied out of band by the
host. The direct provider returns the existing outer shape
`{schema:<admitted source digest>,table:<frame>}` or a sanitized
`{schema:<admitted source digest>,error:{code:<stable code>}}`. The success frame has
version `umf.generated-read-result/1`,
kind `many`, `sourceDigest`, raw `module` and `record`, ordered
`columns:[{field:{module,element},output:<full issued descriptor>}]`, positional
`rows:[[tagged UMF literal or null,...]]`, and `cursor:null`. Each row has the
same arity as `columns`, and the existing issued output/native OID and byte
limits apply before a result is returned. The legacy `/1` `result_frame`
indexes row dictionaries by `out.field.element`, which can overwrite distinct
cross-module fields sharing an element ID; `/2` must not use that lossy map.
The fixed-query issuer refuses any `/1` output set with duplicate element IDs
until that result profile receives a separate qualified-field revision.

The `/2` decoder is distinct from the fixed-query string-token result codec:
the first Rust algebra projects a direct native column and retains its native
PostgreSQL OID. Admission joins each selected source `nativeType` to its exact
OID (`boolean` 16, `text` 25, `varchar` 1043, `int2` 21, `int4` 23, `int8`
20, `numeric` 1700, `date` 1082, `timestamptz` 1184, `uuid` 2950) and the
issued output carrier. Native decoding accepts only driver value classes
qualified by real PostgreSQL 18 evidence for that pair: exact boolean/string,
integer without Python boolean coercion, finite exact `Decimal`, date,
timezone-aware timestamp converted to canonical UTC microseconds, and UUID.
It preserves the full numeric coefficient and refuses unknown driver values
before exposing a row. `char`, `float4`/`float8`, local `timestamp`, bits128
over `bytea` and binary are outside this first native read profile under the
current deployment/lifecycle/raw-read source checks; additional profiles need
separate issuer and native evidence. The fixed `/1` result codec is not used
to convert these `/2` native values.

### G3 additive Boolean and terminal profile

The next profile is `weft.generated-read-algebra/2` with Rust-issued readiness
`weft.generated-read-executable/2`; it is a separate inventoried algebra file
at `algebra/read.json`. Its manifest executor interval is exactly ABI major 1,
minor `2..2`. An executor supporting only minor 0 or 1 refuses it before a
lease; the existing `/1` algebra and fixed-query artifacts retain their exact
bytes and minor intervals. No currently installed cohort is claimed to support
minor 2. The [additive algebra schema](generated-read-algebra-v2.schema.json)
retains every `/1` root member and requires `primaryKey` and `terminals`.

`primaryKeyId` is the exact source Key ID. `primaryKey` is that source Key's
complete ordered component list as `[{fieldId,predicateId}]`. Each
`predicateId` must name an issued arity-one
equality predicate for that exact Field. The Rust issuer proves the source Key
membership and order, native projected columns, exact codec, and one-to-one
Record mapping. Missing, duplicate, nullable, unsupported, or unrepresentable
key components refuse emission. The runtime checks this proof against the
admitted native projection and issuer metadata; it never guesses key fields.

The v2 call is [structurally fixed here](generated-read-call-v2.schema.json):
`{version:"umf.generated-read-call/2",root:{module,record},selection:null|[fieldId],
where:null|tree,orders:[orderId],limit:null|int,terminal,key:null|[taggedValue]}`.
The `where` tree has only issued predicate atoms
`{op:"atom",predicateId,values:[]|[taggedValue]}`, binary-or-more
`{op:"and"|"or",args:[tree,...]}`, and `{op:"not",arg:tree}`. The verifier
accepts at most 64 total nodes, depth 8, and 64 atoms, checks each atom's
arity and codec, and binds values in left-to-right depth-first order. It
emits parenthesized Boolean SQL using the issued atom SQL only, preserving
PostgreSQL three-valued logic. It does not simplify, reorder, or infer a
different predicate. The typed facade implements `Predicate.__and__`,
`__or__`, and `__invert__` as immutable tree construction; Python truth
testing continues to raise. G1 flat `filters` are never silently reinterpreted
as a v2 tree. The public `GeneratedReadCallV2.from_mapping(value)` and
`.to_mapping()` are closed wire codecs: they require the exact schema keys and
supported value types, cap encoded input at 4 MiB, and enforce the same
64-node/depth-8 tree bounds before host admission. They do not resolve Field,
predicate, order, Key, source, or target meaning; that remains the verifier and
issuer's job.

`terminals` in each issued root fixes `first:{limit:1,cardinality:"zero-or-one"}`,
`one:{limit:2,cardinality:"exactly-one"}`, `count:{selectSql,output,
cardinality:"one-integer"}`, `exists:{selectSql,output,limit:1,
cardinality:"row-presence"}`, and `get:{limit:2,cardinality:"exactly-one"}`.
`all` retains the exact binder-only cardinality token `bounded-many` and has no
new issued terminal descriptor. The count output preserves the complete Rust
descriptor and additionally requires `carrier:"integer",nullable:false,
nativeType:{kind:"int8"},oid:20`; exists requires `carrier:"boolean",
nullable:false,nativeType:{kind:"boolean"},oid:16`. The issuer checks one and
only one lowered scalar output before adding these native facts.
The Rust issuer compiles and validates `count.selectSql` as one `COUNT(*)`
projection and `exists.selectSql` as one constant projection over the same
issued `fromSql` and filtered root; it supplies full output descriptors. The
executor only substitutes these issued select fragments into the existing
closed `SELECT/FROM/WHERE/ORDER/LIMIT` assembly grammar. `count` and `exists`
ignore selection and ordering by their issued profile; a caller that supplies
explicit selection or order for those terminals is refused. `exists` decodes
row presence from its issued limit-one query. `first`, `one`, and `get` use
the selected row projection; `one` and `get` fetch at most two rows and refuse
zero or multiple rows. `first` returns a row or `None`. `all` retains G1
bounded-list behavior. A caller-supplied limit is valid only for `all`; the
other terminals use their issued limit or no limit. `get` alone accepts `key`,
requires one value per ordered `primaryKey` component, appends those exact
issued equality atoms to the Boolean tree with `AND`, and refuses explicit
where/order/selection/limit in this first get profile. All other terminals
require `key:null`. Counts are checked for an exact nonnegative integer and
the issued/native result OID; Boolean exists is derived solely from bounded
row presence. Scalar results are not passed through the row-model decoder.

The existing typed `Query.first`, `one`, `count`, `exists`, and `get` method
names and terminal result types remain visible. The G3 facade emits only the
v2 call and refuses unsupported key forms or symbolic `Param` before effect.
The public immutable values are `GeneratedReadAtom(predicate_id,values)`,
`GeneratedReadAnd(args)`, `GeneratedReadOr(args)`, `GeneratedReadNot(arg)`, and
`GeneratedReadCallV2(module,record,selection,where,orders,limit,terminal,key)`.
`GeneratedExecutor.bind_read_v2(call,scope)->BoundReadProgramV2` is separate
from G1 `bind_read`; `BoundReadProgramV2` carries the G1 bound SQL/parameter,
description, obligation, guard, source/target and output pins plus exact
`terminal`, `resultKind`, `cardinality`, and the issuer's count/exists scalar
output descriptor when applicable. It also carries an exact `row_limit` and
canonical `effectiveRowLimit` pin: `all` uses the caller limit or issued root
cap, `first` uses 1, `one` and `get` use 2, `exists` uses 1, and `count` has no
row limit. The native adapter validates returned row count against this pin
instead of inferring it from SQL or parameter positions. The native entrypoint is separately named
`GeneratedNativeTableBinding.execute_read_v2(call,*,identity,scope)`; Batten
maps only a host-configured v2 route and never lets input supply identity or
scope. Neither v1 nor fixed-query binds are a fallback.

The [v2 result frame](generated-read-result-v2.schema.json) is exactly one of:
`{version:"umf.generated-read-result/2",kind:"rows",terminal:"all"|"first"|
"one"|"get",sourceDigest,module,record,columns,rows,cursor:null}` or
`{version:"umf.generated-read-result/2",kind:"scalar",terminal:"count"|
"exists",sourceDigest,module,record,value}`. Row `columns` retain ordered
qualified `{field:{module,element},output}` descriptors and positional tagged
`rows` from G1. `all` has at most the bound limit; `first` at most one;
`one`/`get` exactly one after the native two-row cardinality check. Scalar
`count.value` is `{integerToken:<canonical nonnegative decimal>}` after exact
native int8 OID/value proof. Scalar `exists.value` is `{boolean:<bool>}`
derived from zero or one row of the issuer's constant projection. No scalar
frame has `columns`, `rows` or `cursor`, and row frames have no `value`.
All frames retain the G1 native byte limit and exact source/terminal pins.
Lintel may expose `get_one` only after an independently
host-pinned Record/Key exposure joins this issued primary Key and its result
decoder. `get_many` and Relay connection remain outside G3.

G3 remains a design contract until the Rust issuer provides exact v2 fixtures,
the standard-library verifier proves its Boolean grammar and key joins, and
native PostgreSQL 18 tests prove count OID, exists row presence, cardinality,
and result bytes through the public Host. The candidate distribution versions
and Lintel request-snapshot/Relay capability qualification are open; no
installed artifact may claim this profile from schema conformance alone.

Weft Rust must issue these fragments from admitted UMF model/binding through
its existing raw-read lowering ownership. Python `dsl.render_logical` is a
legacy build compiler and cannot be the new issuer. The first vertical is
filter/select/order/limit/all on one root and only parameter carriers with
qualified exact codecs. The currently implemented captured DSL exposes
`Query.filter`/`where`, `select`/`into`, `order_by`, `limit`,
`all`/`first`/`one`/`count`/`exists`/`get`, `page`, `join` (up to three
to-one edges and explicit aliases), `group_by`/`having`, `related`/
`include_keys`, ranked keyword/vector/hybrid search, plus generated
per-Record `.update()` and action/bulk paths. Field expressions include
Boolean composition, comparison, null, prefix, term, list membership,
distinctness and range forms; aggregate/bucket expressions and optional
parameter variants are present. The generated catalog also offers bounded
streams and async calls. The ordinary generated ORM must preserve these
supported shapes and their refusals, while FEAT-033 additionally requires
model-facing get-many, consistency and action surfaces across tables and
ontologies. Each family is separately versioned and native qualified;
first-slice refusal cannot be presented as complete delivery.

### Runtime package and public seam

The runtime distribution is `umf-access-generated-executor`; the public Python
import is `umf_access_generated_executor`. It is Python 3.11+ and standard-library
only. Schema-specific generated Python/data are separately installable. The
existing `umf_access` native runtime may import this public package but its
ordinary installed dependency closure MUST exclude `weft-sql`, `umf-codegen`,
MiniRacer, a compiler CLI, compiler engine and remote compiler client. Build
tooling alone imports Weft/UMF generators. Generated clients retain their
current standard-library-only imports and public typed method names.

The packaging cut keeps the complete typed and generated SDK in `umf_access`.
Its runtime wheel removes the `umf-access` build console script and the
`umf_access.build` modules. A separate `umf-access-build` distribution owns
those modules at the existing public `umf_access.build` import path, the CLI,
and the pinned Weft/UMF generator dependencies. The source modules have one
physical owner in the build distribution, and the two wheels have disjoint
file records. Both direct wheel and wheel-from-sdist builds must prove that
layout; a wheel-only forced inclusion from a sibling source directory does
not establish the sdist path. Existing compiler-backed
`lifecycle` and `unified.table_reads` APIs remain explicit compatibility
paths with authoring dependencies; generated native execution cannot select
or fall back to them. Moving those compatibility APIs to an authoring package
is a later source-isolation step if a deployed source closure requires it.
This cut is a packaging target, not qualification of a built wheel. The
initial `umf_access` source reported `0.1.0.dev4`; the current packaging
candidate reports `0.1.0.dev9` while Batten's provider metadata still pins
`0.1.0.dev8`. The codegen source tree reports `0.1.0a1`, but the working
Batten approval wheel is `umf-codegen==0.1.0a5`; the candidate build
distribution pins that tested wheel separately from its source metadata.
Neither installed candidate cohort nor its transitive
dependency closure is qualified until versions align and clean-environment
wheel tests pass. No `.js`, `.gz`, `.wasm` or `_assets` compiler payload was
found under `python/umf_access/src`; the observed boundaries are Python build
CLI/modules and lazy Weft/`umf_codegen` imports.

```python
def prepare_generated(
    manifest: GeneratedManifest,
    files: GeneratedFiles,
    trusted: TrustedArtifactRef,
    target: TargetBinding,
) -> GeneratedExecutor: ...

class GeneratedExecutor(Protocol):
    def bind(self, call: GeneratedCall, scope: ExecutionScope) -> BoundProgram: ...
```

For the first fixed-query executable profile, `GeneratedCall` contains the exact
declared operation and tagged input map; selection, paging, invocation key and
unrecognized parameter IDs refuse. The binder verifies the issued parameter
order, slots, parameter sources and closed codec profile, then uses those codecs
to produce exactly one `nativeInputs` map in original Weft parameter order.
It adds only that member to an owned copy of the sealed Weft `program`.
`BoundProgram.program_json` is immutable canonical bytes for this complete
bound program. It retains the issued `nativeDescriptionSql`, output descriptors,
result/native guards, ordered parameter sources, obligations and source binding
so the existing UMF native reader can run its description OID check,
`native_arguments`, column check and `result_frame`. Other `BoundProgram` fields
are derived views and cannot override those bytes. `decoder` is exactly
`umf.table-read-result/0.1`. The Python binder has no SQL parser or alternate
output decoder.

`prepare_generated` validates inventory, independent build receipt, source,
target and executor ABI before exposure. `bind` accepts only declared operation
IDs or a tree of generated algebra node IDs and exact tagged inputs. It returns
inventoried parameterized SQL, ordered exact values, result decoder reference,
native obligations, source/target digests and original key if relevant. The
binder may select/compose only generated schema-specific fragments and execute
their issued exact codec instructions. It MUST NOT parse source/SQL, construct
identifiers/operators from caller strings, call `compile_admitted`, invoke any
compiler or fetch a replacement artifact. Unknown node/transition, unsupported
value/profile, excess capacity or ABI mismatch refuses before native acquisition.

The native runtime keeps current source/head/correspondence, role/policy,
request-snapshot, transaction/cancellation, result frame, cursor and authenticated
outcome checks at execution. The artifact does not certify live authority. The
existing `umf.access/1` wire retains its qualified meaning; `/2` adds selected
fields, connection/request consistency, principal kind and outcome metadata
where required by Lintel/Relay. Old clients do not silently acquire `/2`.

### Native table admission and first read slice

At build time, the original-source verifier runs under the explicit build or
upload capability. It writes canonical UTF-8 JSON at
`native/native-table-source.json` with profile `umf.native-table-source/1`,
containing only the already verified facts used by the runtime lifecycle
checks: `version`, `bundleDigest`, `sourceDigest`, `configurationDigest`,
`configuration` (`schema`, `module`, `ownerRole`, `personRole`, `batchRole`,
`groupRoles`), `expectedCatalog` (`tables`, `checks`), and `operations`
(exact declared ID and `body.kind` pairs). The build also writes selected
Weft programs; each program must match one declared operation and the same
source/module/binding pins. The [projection schema](generated-native-table-source.schema.json)
fixes this file's structural keys. Duplicate IDs and source/operation mismatch
refuse admission. The file
digest is in the final manifest inventory and trusted receipt. Its source
digest must equal `manifest.source.sha256`; its bundle input must match the
build receipt's `source.bundleInputDigest`. These are verifier-issued source
facts, never caller-supplied metadata or a fresh runtime interpretation of
UMF JSON. The original source bytes remain recoverable for explicit authoring
and audit but are not parsed by the deployed call path.

The standard-library artifact verifier exposes an immutable, opaque
`AdmittedNativeTable` view only after the receipt, inventory, source, target
and ABI checks succeed. The native adapter accepts this view, not an arbitrary
source dictionary. It adds `prepare_generated_table_head(admitted, reference,
*, statement_timeout_ms, lock_timeout_ms) -> TableHeadProbe` and
`prepare_generated_table_correspondence(admitted, reference, *, principal_role,
audience, statement_timeout_ms, lock_timeout_ms) -> TableCorrespondenceProbe`.
Those functions use the existing installation-reference digest/pin validation
and existing fixed SQL observations. They do not invoke `umf_codegen` or
MiniRacer. The reference remains trusted host configuration and never comes
from a client request or from the artifact alone.

`NativeTableBinding.from_generated(session, admitted, reference, executor,
*, cursor_secret, outcome_secret, target)` derives its module, source digest
and operation kinds from the admitted view. A generated reader obtains an exact
bound program from `executor.bind` and then uses the existing per-call native
lease, operation head and role-scope observation, `_check_principal`, native
description and result-column checks, SQL execution and result framing. Its
first qualified profile is one fixed declared query without paging or batch.
The existing `prepare_table_head(bundle, reference)`,
`prepare_table_correspondence(bundle, reference)` and native binding constructor
remain explicit legacy/authoring entry points; Batten's ordinary host factory
uses only `from_generated` and never falls back to those compiler-backed paths.
Generated preparation checks session policy role, catalog-only mode and schema
before lease acquisition. Each call rechecks the live installed generation,
principal and audience role scope inside its transaction; artifact admission
does not cache a lease or grant.

Qualification for this first native slice requires a build fixture produced by
the actual original-source verifier and Weft Rust exporter; tampered projection,
receipt, reference, target and codec must refuse before connection acquisition.
An actual PostgreSQL 18 test must execute the declared query under person and
batch identities with `umf_codegen`, `weft` and MiniRacer absent from the runtime
environment, then demonstrate refusal for a stale head, wrong principal,
changed role scope and native description mismatch. The test must verify the
read-only lease, shared lifecycle lock, cancellation cleanup and exact result
frame. This evidence qualifies only the selected declared-query profile; it
does not qualify composed queries, writes, or Lintel request consistency.

## Successor composed-read native frame

The existing `/1` and `/2` algebra files remain byte-immutable candidates. Their
literal `pg18-read-frame/0.1` guard is not evidence of a server byte guard: the
current composed SELECT fetches rows before the Python frame-size check. Native
qualification of composed reads requires additive
`weft.generated-read-algebra/3`, readiness
`weft.generated-read-executable/3`, and executor ABI major 1, minor 3. An old
composed algebra must not be promoted in place. Fixed declared queries retain
their separate minor-0 wire profile and existing receipts. A successor executor
may admit old `/1` and `/2` bytes for inventory inspection, but ordinary bind
and native execute refuse them before lease acquisition. Historical small-result
proofs do not authorize continued unguarded execution.

Each `/3` root has an exact `nativeReadGuard` object:

```json
{"profile":"pg18-composed-native-frame/1","byteMetric":"pg18-row-json-utf8/1","maxNativeBytes":8388608,"sqlstate":"22012","partialFrames":false,"template":{"version":"weft.pg18-composed-frame-template/1","sql":"<Rust-issued closed SQL text>","sha256":"<SHA-256 of exact UTF-8 SQL text>"}}
```

The Rust PostgreSQL query-wire owner issues the template with exactly one
`{{SOURCE_SQL}}` and one `{{RETURN_COLUMNS}}` slot, plus each Field's exact
`frameSelectSql` raw-typed outer column reference. Each root additionally has
`frameOrdinalSql` with exactly one `{{ORDER_SQL}}` slot and
`frameScalarOrdinalSql` for count/exists; those ordinal fragments and the
scalar terminals' `frameSelectSql` are Rust-issued. The executor validates the
template/profile/slots and inserts only
the already admitted composed SELECT and selected issued column references.
It does not parse UMF source, lower SQL or generate a wire codec. The source
SELECT uses only issued projection, predicate and order fragments. Row
terminals project `ROW_NUMBER() OVER (ORDER BY <same issued total order>)` as
`__weft_ordinal`, retain that order for source `LIMIT`, and the outer frame
orders by the ordinal. Scalar terminals project an issued constant ordinal.
The final outer projection returns the original raw typed columns; native OID
and descriptor checks remain exact.

The template materializes the bounded source rows. A materialized server guard
computes the sum of
`octet_length(convert_to(row_to_json(frame)::text, 'UTF8'))` for every fetched
row, including an overflow lookahead row. `convert_to` makes this the
uncompressed UTF-8 PostgreSQL row-JSON byte metric regardless of database
encoding; the metric includes the hidden ordinal and is not a claim that
Python's tagged response frame has identical bytes. The Rust-issued outer
query uses `LIMIT ALL OFFSET (SELECT 1 - ok FROM guard)` to force the aggregate
gate without clipping passing rows. It must raise PostgreSQL SQLSTATE `22012`
on excess before result rows can be delivered. The native adapter continues
to check the complete tagged response against 8 MiB before returning it and
never exposes a partial frame. The template's exact SQL, including the
non-foldable division-by-zero branch and guard evaluation order, is Rust-issued
and independently proven on PostgreSQL 18; a copied metadata claim is not
sufficient.
The [closed v3 schema](generated-read-algebra-v3.schema.json) checks those
members structurally; the verifier checks exact SQL grammar, issuer aliases,
template SHA-256, source and target joins, and the number and position of every
slot. A generic runtime SQL parser or compiler is outside this profile.

Fetch caps and completion are terminal-specific. `all()` without explicit
`.limit()` fetches `maxRows + 1` (1001 for this profile) and refuses with
`LIMIT_EXCEEDED` if the extra row exists; it never returns a silent prefix.
Explicit `.limit(n).all()` fetches `n` and returns that intentional authored
prefix. `first()` fetches one; `one()` and `get()` fetch two and refuse zero or
multiple rows; `exists()` fetches at most one; `count()` returns one checked
int8 scalar. No root-wide `includesLookahead:true` claim applies to these
different terminals. The required native proof covers an oversized TOAST
value, JSON-control-escaped text, implicit-all overflow above 1000 rows,
explicit limit, duplicate `one`/`get`, exact OIDs, SQLSTATE `22012`, and no
partial provider frame. The `/1` call cannot distinguish implicit from
explicit limit and does not gain these semantics by renaming its guard.

## Generated request snapshot and primary-Key batch

The next additive artifact is `weft.generated-read-algebra/4`, readiness
`weft.generated-read-executable/4`, with executor ABI major 1, minor 4. Its
existing `/3` roots and server-frame guard retain their meaning. Each root
adds exactly one `getMany` descriptor under the
[`/4` structural schema](generated-read-algebra-v4.schema.json):

```json
{"profile":"weft.generated-key-batch/1","maxKeys":100,"keyId":"primary","keyFields":[{"fieldId":"board/id","codec":{"profile":"weft.query-codec-instructions/1","steps":[]}}],"keyTupleSql":"(%s::pg_catalog.int8,%s::pg_catalog.numeric)","sourceSqlTemplate":"<Rust-issued SQL with {{KEY_ROWS}} and {{SELECT_COLUMNS}}>","sourceTemplateSha256":"<SHA-256>","ordinalOutput":{"name":"__weft_ordinal","carrier":"integer","nullable":false,"nativeType":{"kind":"int8"},"oid":20},"presentOutput":{"name":"__weft_present","carrier":"boolean","nullable":false,"nativeType":{"kind":"boolean"},"oid":16}}
```

The example codec placeholder denotes the complete existing issued codec;
an empty instruction list is not executable. `keyId` and ordered `keyFields`
must equal the root's original primary Key ID and `primaryKey` field order.
Each codec is the Rust-issued exact non-null Key input codec, not inferred
from a Python value. `keyTupleSql` has exactly one DB-API slot for a host
generated zero-based input ordinal and one per Key component, in that order.
The verifier checks its slot count, exact Rust raw-read logical carrier casts
(integer and decimal use `numeric`; the ordinal alone uses `int8`), template SHA-256,
exactly one `{{KEY_ROWS}}` and `{{SELECT_COLUMNS}}` slot, and the source table,
Key, field, OID and target-binding joins. No caller supplies SQL, ordinal,
column identifier or operation program.
The issuer refuses a relation, presence, join or selected-column fragment that
contains either template marker literally; inserted SQL cannot introduce a
second expansion site. DB-API transport escaping applies to physical names,
so an identifier containing `%s` remains data in the issued SQL and does not
become a binding slot.

Rust issues a source template with an ordinal `VALUES` input relation and a
left join on the actual bound primary Key under native row-level security.
Missing and denied rows both become absent slots. The source projects the
input ordinal, a Boolean presence witness from a non-null native Key, and
only selected raw typed Fields. The executor repeats the issued tuple for
1–100 keys, binds each enumerated ordinal and codec-normalized component,
then inserts those rows and the selected issued Field projections into the
two closed template slots. It wraps the result in the `/3` server byte guard,
including all requested and unavailable slots. The native adapter checks
ordinal OID 20, presence OID 16, every selected Field OID, exactly one ordered
row for each input ordinal, and no extra row before release. It does not
promote a singleton `get` loop or a handwritten IN query to this profile.

The compiler-free public executor adds
`GeneratedGetManyCall(module, record, key_id, keys, fields)` and synchronous
`bind_get_many(call, scope) -> BoundKeyBatchProgram`; `keys` is an immutable
tuple of ordered tuples of exact tagged Key literals, and `fields` is an
immutable tuple of issued opaque Field IDs. The binder snapshots values,
validates 1–100 keys and selected fields, then issues only parameters and
closed template insertion. It never receives a provider connection.
The admitted `/4` executor also exposes pure
`validate_get_many_key(module, record, key_id, components)`. It checks one
ordered Key tuple with the same Rust-issued component codecs and normalization
helper used by `bind_get_many`, returning immutable normalized components or a
fixed generated-execution refusal. It requires the exact admitted `/4` root,
Key ID and arity, applies the binder's canonical input bound, and opens no
scope, SQL program, native lease or authority. A frontend may use this exact
validator to turn one malformed Node ID into a null slot before grouping valid
IDs; a separately generated model validator is not a substitute for parity
with the issued Key codec.
`GeneratedNativeTableBinding.open_request(identity, scope, *, data_session)`
is an asynchronous context manager returning a request-owned
`GeneratedReadRequest` with `execute_get_many(call)`. It returns exact
`umf.generated-key-batch-result/1`:

```json
{"version":"umf.generated-key-batch-result/1","sourceDigest":"<sha256>","bindingDigest":"<sha256>","module":"board","record":"Task","keyId":"primary","fields":[{"module":"board","element":"title"}],"items":[{"key":[{"string":"task-1"}],"values":[{"string":"A"}]},null]}
```

`items` has exactly one position per requested key, including duplicates;
each present item copies the corresponding admitted input Key and has exactly
one tagged value per selected Field in field order. A null slot reveals no
missing-versus-denied distinction. Selected required Field null or wrong
carrier, unexpected ordinal, duplicate native row, or mismatched source/Key
refuses the whole batch; no partial result escapes.

On failure `GeneratedReadRequest.execute_get_many` raises the UMF public
`GeneratedNativeError`, a `SessionError` subclass with one fixed `code` from
`DENIED`, `INVALID`, `UNSUPPORTED`, `LIMIT_EXCEEDED`, `SCHEMA_MISMATCH`,
`PRECONDITION_FAILED`, or `BUSY`. The exception text contains only that code;
driver diagnostics, SQL, and input values are never exposed. The request is
poisoned before the exception is raised. Even if a caller catches the error,
the same fixed-code failure is re-raised at request-context exit after task
drain and lease cleanup, so a poisoned request cannot appear to complete
successfully or return a partial batch. Cancellation propagates as
`CancelledError` after cleanup.
No acknowledgement API clears a poisoned request. The host keeps the request
context around the entire frontend operation; if its exit reports a failure,
the frontend discards any GraphQL execution result, including earlier field
data, and emits one safe request-level error without `data`. A generic host may
carry the original exception as a private cause for an optional UMF adapter to
map its fixed code; unknown causes map to `BUSY` and never expose diagnostics.

The request context owns two distinct adapter-owned native leases from the
same configured factory and policy. The current read-committed guard lease
holds the shared generation lock. Only after current head/principal/role
admission does it open a fresh read-only repeatable-read data lease; distinct
backend identities and matching source/role facts are required. Every call
serializes on the request, checks current guard authority before and after
the data read, checks data-session settings before and after, and executes
on that held data lease. It must not call the existing per-call generated
reader, which would open a hidden third lease. Host deadline bounds both
leases. Any read, settings, authority or cancellation failure poisons the
context; exit cancels/drains in-flight tasks, rolls back and releases both
leases before cancellation propagates. A caller-owned transaction or factory
unable to provide two distinct concurrent leases refuses this profile.

The historical local UMF `0.1.0.dev4` wheel contains a public request-read
candidate with two-lease mechanics, and Lintel's local PostgreSQL 18.6 receipt
reports 28 released of 28 acquired leases. That candidate uses compiler-backed
`_source_for`/`_prepare_owned`; the current UMF source has no
`AsyncTableReader.request`, snapshot opener or repeatable-read probe method.
Those facts make the candidate an implementation reference, not evidence that
current generated execution already supports request snapshots. The new
generated path prepares the verified projection and probe without source
compilation or an unconditional thread hop. Native qualification requires
same-view repeated reads and interleaved updates, duplicate/missing/denied
ordered keys, revocation before response, settings drift, deadline,
cancellation/drain, all leases released, PostgreSQL 18 guard/OID checks, and
separate two-connection proof for each target host driver before advertising
`request-snapshot-1`.

## Candidate native cursor preflight after the v5 issuer

The reviewed Rust `/5` issuer and its schema add an eligible forward-connection
root while preserving `/4` read and Key-batch descriptors for roots outside
that connection profile. The [issuer SQL receipt](../../../../../weft/docs/helix/04-build/evidence/generated-connection-v5-20261104/README.md)
proves the forward/prior templates on local PostgreSQL 18.6 for a C-collated
text Key, a parameterized filter, `first=0`, lookahead, an after Key and a
physical name containing `%s`. It does not admit a runtime `/5` executor,
authenticate a cursor, prove an 8 MiB overflow refusal or qualify a native
connection result. The following native seam and names are **provisional**
until the pure binder, token format and native result have separate review.

The provisional pure `/5` binder bounds decoded `after` text to 128 KiB UTF-8,
the conservative escaped call input to 1 MiB, and the canonical bound-program
receipt to 8 MiB. The filter preflight permits at most depth 8 and 64 total
nodes, matching the Boolean-tree binder. Inputs exceeding byte or structural
limits return `LIMIT_EXCEEDED`; malformed Unicode or filter shapes return the
fixed `INVALID` refusal. These limits apply only to the new `/5` call and its
internal bound-program receipt; generated manifest admission remains capped at
4 MiB, and `/4` behavior is unchanged.

`GeneratedCursorScope(application_id, application_digest, api_digest,
host_operation_id, allowed_field_profile_digest)` is an immutable, explicitly
configured host-composition pin. `application_id` and `host_operation_id` are
1–256 UTF-8 bytes without NUL; the three digests are 64 lowercase hexadecimal
SHA-256 characters. The final digest covers the exact allowed
Field IDs and descriptors jointly admitted by the artifact and prepared API
exposure for that route; a selected Field tuple must be a subset of that
profile. Its preimage is canonical JSON
`{"version":"umf.allowed-connection-fields/1","scalarCodecProfile":"<id>","fields":[...]}`
with Fields sorted by issued Field ID; each entry carries that ID, exact source
Field ref, issued output/native OID descriptor, and the prepared Field's
`scalar` and `nullable` values.
An absent or ambiguous artifact-to-exposure join refuses composition.
The native binding receives its allowed scope from trusted composition and
compares a call's scope with it exactly. It does not read an application ID or
principal from the opaque `ExecutionScope.application` object, infer an
operation from a request body, or add a Batten authority getter. The Batten
route must match its configured host operation ID before calling UMF; Host
continues to prove that its request scope is issued and active. Within UMF,
`ExecutionScope.api_digest` must match the typed scope, its principal must be
the exact `SessionIdentity` supplied to the native binding, and its consistency
must be `request-snapshot/1`. None of these structural comparisons grants
native authority without the existing live principal, role, head, policy and
correspondence checks.

The proposed synchronous, connection-free
`GeneratedNativeTableBinding.prepare_forward_connection(request, *, identity,
scope) -> PreparedForwardConnection` accepts immutable selected
root, Field, filter and `first` values plus, if present, an opaque `after`
token. It checks the
route registry's `GeneratedCursorScope`, the current admitted `/5` artifact,
eligible root, issued Key/codec/order/allowed Field profile, bounded token
syntax, HMAC and exact cursor context. After authenticating the token, it
forms the pure executor call with the decoded Key position, then delegates
filter/Key normalization and closed SQL binding to the verified executor; it
never parses UMF
source, lowers SQL, opens a native lease or performs a live head check. A
rejected token or unsupported root returns a fixed refusal before this call
can acquire a lease. The returned nominal, immutable prepared object is issued
by that binding instance and captures the exact `ExecutionScope` object,
`SessionIdentity`, typed cursor scope, normalized call, bound forward/prior
programs and their source/target/algebra pins. A request may consume it only
through the same binding, with the same scope object and identity; it
revalidates the artifact/program digests and call pins before either query.
The prepared object carries only issuer-generated SQL and parameters and
cannot supply a new SQL fragment.

The token authentication context is versioned and includes the typed app/API/
operation pins, native `SessionIdentity.kind` and `subject`, admitted
source/target/algebra and trusted installed head/reference
pins, the eligible root/Key and allowed Field profile, normalized filter and
fixed C-ascending order, and the exact edge Key position. The allowed Field
profile comes from the typed composition pin; the token does not
bind one selected projection, so a later permitted selection may change. It
also excludes `first`, request/lease/deadline IDs, backend/transaction facts
and the ephemeral Apps `Actor.session` handle. UMF signs the canonical
context with `SessionPolicy.cursor_secret(identity, root_secret)`; the derived
secret is never serialized. Current head and role are
still rechecked on the read-committed guard lease before and after both the
forward and prior queries on the held repeatable-read data lease. A changed
live head, role, policy or correspondence refuses the whole request. Neither
probe opens a third lease or releases a partial connection result.

The candidate native result frame has exact top-level keys
`{version,sourceDigest,bindingDigest,module,record,fields,edges,pageInfo}` with
`version="umf.generated-forward-connection-result/1"`. `fields` is the
ordered selected source Field-ref array; each ref has exact `{module,element}`.
`edges` has at most `first` items, each with exact `{cursor,node}`. Its `node`
has exact `{key,fields}`: `key` is `{keyId,components}` with the issued primary
Key ID and one tagged string component decoded independently from the
native Key column; `fields` maps only selected qualified Field IDs to tagged
UMF literals or admitted null. The Key is present even when the selected
projection omits its scalar Field, and is not silently exposed as a selected
Field. `pageInfo` has exact boolean `hasNextPage` and `hasPreviousPage`.
`sourceDigest` and `bindingDigest` must match the admitted artifact and target.
The issuer's ordinal column is checked for OID and sequence and omitted from
this public frame. The server guard covers every fetched row, including the
lookahead; cursor and tagged-value expansion is counted against the native
8 MiB response bound before an edge is appended. Frame refusal returns no
partial edges and poisons the held request. This frame remains a candidate
until the route registry and native result evidence are reviewed; it does not
alter `/4` result frames.

`GeneratedReadRequest.open_request(...)` currently acquires its two native
leases on context entry, before Lintel calls a field resolver. Therefore an
invalid-token **zero-lease** claim requires host/Lintel to call the pure
preflight for every connection invocation before entering that context, or to
introduce an equivalently reviewed lazy selected-session opener that
preflights all connection invocations before its first acquisition. Lintel's
current parsed-document/variable validation precedes `executor.session`, but
the existing `Session.connection` sees `after` only inside the opened session.
The consumer must resolve that timing join explicitly; preflighting one
field after another field has already opened the request cannot prove a
whole-request zero-lease refusal. Once opened, the existing two-lease
request-snapshot lifecycle, guard-after-read, poison, drain and no-partial-data
rules apply. No `connection.forward=edge-cursor-1` capability is advertised
until executor, native, Host and Relay evidence covers these joins.

### Prospective whole-operation connection planning join

The first connection consumer profile plans only root connections whose
arguments and selected Fields are known after GraphQL document validation and
variable coercion. Lintel must collect every root connection across aliases,
fragments and active directives, using the same effective selection logic as
its resolvers, before opening its request session. The plan freezes each root
response key, issued operation, coerced arguments, `first`, `after` and selected
Field IDs. Duplicate response keys with conflicting calls refuse. Nested or
related connections depending on rows discovered later are unsupported in this
profile. Node and Key-batch roots may share the same operation and the same
single request snapshot, but every connection token is authenticated before
the two native leases are acquired.
The first consumer stages connection calls only. Existing validated Node and
Key-batch calls may execute on the same held request through their ordinary
selected Host gate; they are not members of the connection plan's one-use
multiset. Only planned connection calls are matched and consumed exactly.

The native binding accepts an immutable constructor-pinned mapping from Host
operation ID to `GeneratedConnectionRoute(module, record, cursor_scope,
allowed_field_profile)`. It exposes the checked mapping through its public
read-only `connection_routes` property for independent Host composition joins.
Every route must refer to an eligible issued Record in the binding's native
module; all routes share the same app ID, app digest and API digest, while
each Host operation ID and allowed Field profile is pinned independently.
Distinct operations may share a Record. Duplicate operation IDs refuse. The
same binding and held request must serve all planned routes; creating one
binding or lease pair per root cannot satisfy this request profile. The
two-Record native source proof covers this binding-level reuse; Host/Lintel
whole-operation planning and capability evidence remain separate gates.

A Lintel planned session passes the complete immutable connection-call tuple
to `Host.open_selected_session(calls=...)`. Before starting its native
resource, the Host verifies the issued scope and capability pins, calls the
selected provider's synchronous pure `prepare_selected`, and rechecks its
scope and pins. The provider invokes this binding's
`prepare_forward_connection` for each connection and returns one nominal,
single-use prepared request tied to that scope and ordered tuple. The Host
passes that opaque provider-issued plan to the selected task owner; the
provider checks its issuer, scope object, call equality and one-use state
before entering the native request. The held `GeneratedReadRequest` executes the
prepared forward and prior programs on its existing read-committed guard and
repeatable-read data leases. A resolver cannot replace a planned call or
create a new native request pair. Host invocation still performs its normal
before/after authority checks for each selected operation. This proposed
consumer join does not modify the frozen `/4` profile or establish native `/5`
qualification; exact Python protocol names remain open until the transport,
provider and Lintel source surfaces are reviewed together.

If GraphQL requests a Node ID or edge cursor without a user-visible scalar
Field, an internal primary-Key projection must be explicitly present in the
issued eligible root and host-pinned allowed Field profile. It may be used to
form the authenticated cursor or Node ID, but cannot expose an unadmitted
scalar in the GraphQL result.

## Proposed ordinary generated `page` family

Ordinary `Model.objects...page()` remains an explicit `UNSUPPORTED` method in
the generated client. This proposed successor is distinct from the closed
`weft.generated-read-algebra/5` Relay connection family. Its name, schema,
artifact ABI minor and Python signature are provisional until a source and
target compatibility review; it changes no `/5` bytes or current catalog
behavior. The first bounded PostgreSQL profile may cover a single generated
Record with one required string primary-Key component, issued C-ascending
ordering and no other order or join. That subset is a delivery step, not a
claim that the complete supported authoring query algebra has been migrated.

The proposed fluent method is
`page(*, size:int, after:Continuation[K] | None=None, snapshot:bool=False) -> Terminal[Page[R,K]]`,
materialized by `await client.run(terminal)` as the
existing immutable `Page(items:tuple[R,...], next_after:Continuation[K]|None)`.
This preserves the current DSL terminal and generated-client execution shape;
the generated catalog's separate named function returns `Page` directly. The
generated Row and Key DTOs and tuple selection type must remain statically
checked. The capture DSL keeps its authoring signature with symbolic
`Param[K | None]` and a literal declaration-time `size`. No decorator,
declaration module or manual catalog is required for the proposed ordinary
call. `snapshot=True` must refuse before effects on PostgreSQL 18 and Lakebase
18, as it does for the current catalog
page build. Delta snapshot and Ashlar behavior remain target-specific and
require their own generated execution evidence. A live page does not promise
a cross-page snapshot.

Weft must issue the Keyset predicate, total order, hidden sort/Key outputs,
exact native output/codec and OID descriptors, bounded page-size slot, lookahead
and server-side byte guard from its owning read semantics. The executor may
mechanically bind only those issued fragments and slots. It may not compile a
new lexicographic predicate, reinterpret a Relay edge token, call a compiler,
or synthesize an owner cursor from display values. A new page call and bound
program must be immutable and checked against the admitted source, binding,
target, original Key and issued order before native admission. Runtime returns
the complete typed sort vector, including null/missing markers and appended
Key components, plus an original owner token if that target issues one.
Continuation context follows CONTRACT-072: current target/catalog/entry or
issued-program identity, variant, exact non-continuation inputs and optional
snapshot vector must match before page data SQL. Current role/policy and native
head checks remain live on every page; a continuation grants no authority.

The PostgreSQL-first rule binds the exact requested `size` into the issued
non-continuation input set and continuation identity. It must be an exact `int`
within the Weft-issued row bound; `bool`, zero, over-bound values and a changed
size on a later page refuse before page data SQL. This follows the current
PostgreSQL catalog's declared literal size and separately issued
`__umf_page_size` stream override: `stream_page_size` requires the original
slot and bound, and `postgres_read` includes that effective size in its
continuation-identity values. The older native table cursor also binds size,
but it is a separate profile. Delta's current identity construction does not
bind its effective stream-size override in the same way, so this rule is not a
Delta compatibility claim. A changed filter, order, Key or target likewise
refuses before page data SQL.

For the first PostgreSQL profile, the issued order has one required string
primary-Key component in C ascending order. The page continuation preserves
the exact native sort value and reconstructs the original generated Key DTO;
the Key and sort value must agree on resume. `owner_cursor` is `None` and
`snapshot_versions` is empty in this profile, matching the current PostgreSQL
owner; neither field is dropped from the public `Continuation` type or
reinterpreted for other targets. The catalog owner emits `next_after` when an
exact full page is returned, even if the following page is empty. The new
issuer and materializer must preserve that conservative exhaustion behavior
unless separate compatibility evidence authorizes a change. The cursor remains
inert navigation data, not authority; live admission is repeated per page.

The proposed implementation uses a **new closed**
`weft.generated-read-algebra/6` schema with a per-root
`weft.generated-ordinary-page/1` descriptor, distinct immutable
`umf.generated-ordinary-page-call/1` and result envelopes, and a manifest
executor ABI minor 6 handshake. These identifiers are prospective until the
Rust issuer, schemas and differential tests are reviewed; they do not amend
the exact `/5` algebra, Relay cursor or installed wheel cohort. The issued
descriptor must pin the Key/source Field identity, C order, native codec/OID,
size slot and maximum, complete guarded page SQL, hidden sort output, and
continuation identity inputs. Unsupported roots get an explicit closed refusal
descriptor, never a fallback to runtime lowering or to a Relay connection.

### Proposed combined-profile ordinary Page transport seam

For the proposed additive combined `/7` profile only, the public
`GeneratedOrdinaryPageCall.to_mapping()` and `from_mapping(object)` use the
already named `umf.generated-ordinary-page-call/1` version. The mapping has
exactly `version`, `rootId`, `selectedFieldIds`, `where`, `size`, `after`, and
`snapshot`. `rootId` is the existing escaped `module/record` algebra key;
`selectedFieldIds` is the existing ordered tuple of distinct IDs drawn from
the issued root's Field inventory, including the empty projection. There is
no new eight-Field Page limit; the Page `/6` preparation and call budget remain
the admission bounds. `where` is null or the unchanged closed
`GeneratedReadCallV2` Boolean wire tree: `atom` has exactly `op`,
`predicateId`, `values`; `and`/`or` have `op`, `args`; `not` has `op`, `arg`.
The existing tagged scalar or null literal grammar, at most 64 nodes, depth
eight, and issued predicate arity/codecs apply. No alternate filter or SQL
text enters the call. `size` is an exact integer from 1 through 1000.
`snapshot` is exactly false for this PostgreSQL profile.

`after` is null or an exact object with `version`, `identityDigest`, `key`,
and `sortValue`. Its version is
`umf.generated-ordinary-page-position/1`; `identityDigest` is the existing
32-byte position digest encoded as exactly 64 lowercase hexadecimal characters.
`key` and `sortValue` are separately encoded existing tagged literals. The
issued Key codec, equality of the decoded sole sort value and Key, and the
identity bound to root, artifact, source, target, selection, filter, and size
are checked by the verified executor before native data SQL. A Relay edge
cursor is never accepted as `after`. The codec preserves selection order and
Boolean argument order; mapping member order has no meaning. A raw JSON
transport rejects duplicate members before producing the mapping. The mapping
parser rejects extra or missing members, unknown versions, wrong scalar types,
and noncanonical digest spelling.

The existing typed Page call preflights only `(rootId, selectedFieldIds,
where, size, snapshot)` against its 1 MiB conservative JSON-like budget;
`after` is excluded. The position separately preflights `(key, sortValue)`
against 128 KiB. Those checks count at most 4096 nodes and depth 16, charging
eight bytes per node and six times each string's UTF-8 length to cover JSON
escaping. The `/7` codec reconstructs these same DTOs and applies the same
logical checks; it does not replace either with a total-call byte limit.
Before copying, freezing, canonical serialization or large scalar conversion,
the mapping parser applies a structural node/depth/byte preflight and a 2 MiB
outer wire ceiling. That transport ceiling allows the full 1 MiB call context
plus 128 KiB position and the fixed envelope/member syntax for at most 64
Boolean nodes; encoder and decoder must demonstrate that every `/6`-valid
typed Page call/position serializes below it. The Host's existing 8 MiB
transport snapshot remains a separate outer gate. These wire methods adapt
the existing immutable Page call and position DTOs; they do not add an
execution or compiler route.
The neutral Batten Host snapshot currently permits 16384 value nodes. Its
earlier 4096-node limit was not shown to block a semantically eligible Page
call: the selected native table has at most 1600 columns, the admitted Page
Boolean tree has at most 64 nodes, and the tagged position has a fixed small
shape. Under Host's value-node counting, even the conservative all-atom bound
with a full selection and position is at most 1998 nodes including the
`{page: ...}` wrapper. A Page-shaped 5000-node generic transport test proves
only neutral Host capacity, not a valid Page call. This correction does not
weaken the separate Page logical, 2 MiB wire, or Host byte/depth preflights.
The verified executor exposes a public, immutable eligible-Page root projection
of `(rootId, module, record)` from its already validated algebra and
`prepare_ordinary_page(call)` remains the per-call admission/identity method.
No consumer needs private executor fields or an independent interpretation of
the Page descriptor. A public pure `valid_ordinary_page_result(result, call,
executor)` predicate derives a fresh authoritative preparation from that
verified executor and call; it never trusts a caller-constructed
`PreparedOrdinaryPage`. It checks the exact existing result envelope,
source/binding/artifact/receipt/algebra/program/template/identity pins, ordered
Field descriptors, ordinal rows, tagged values and byte/row limits before a
Host exposes the frame. It uses the verified executor's admitted metadata and
issued codecs; it does no native I/O or Row DTO materialization. The SDK
materializer retains its independent typed Row/Key/Continuation checks.

For example, an initial empty-projection call is
`{"version":"umf.generated-ordinary-page-call/1","rootId":"demo/Note","selectedFieldIds":[],"where":null,"size":2,"after":null,"snapshot":false}`.
The existing `umf.generated-ordinary-page-result/1` frame and typed
`Page`/`Continuation` materializer remain the response contract; a Host
wrapper does not invent a second Page result schema. These identifiers are
implementation targets for `/7`, not accepted support claims or changes to
frozen `/5` and `/6` artifacts.

Qualification starts with the eligible one-Key C-order profile and explicit
refusals for other forms. It must then preserve mixed directions, explicit null
placement and missing markers, exact numeric/instant values, complete
multi-component Key ties, joined and related rows, projections excluding sort
Fields, source/target-specific snapshot forms and owner continuations. Those
forms need their own Rust-issued closed fragments/codecs or explicit target
refusal; the Relay profile and finite captured queries cannot fill this gap
for ordinary fluent calls. Required evidence includes typed SDK use, initial/
next/exhausted pages, changed-context refusal before a lease, deleted-anchor
behavior, guarded lookahead and oversized rows, native policy/head checks,
installed compiler-free packages and differential continuation tests against
the currently qualified page owner.

## Candidate Required-Inner-Join Read Slice (ABI 1.8)

The next generated ORM semantic family is one compiler-free, issuer-owned
required to-one inner join. It uses ABI `1.8`, read algebra `/8`, native source
`/3`, caller call `/3`, and result frame `/3`. These identifiers describe the
source candidate and are not a release or installed-runtime qualification.
The exact Weft algebra schema is mirrored with its upstream origin and SHA-256
in the schema registry above.

Native source `/3` preserves the complete original Relationship declaration
and identity inventory alongside exact verified catalog Key and Foreign Key
rows. A Relationship is admitted only when its directed source/target are
single Records, target multiplicity is exactly one, original target Key order
matches the enforced Foreign Key and target unique Key, and the source binding
maps every ordered logical Field pair to verified physical columns. Other
relationships remain explicitly refused with bounded reasons; their presence
does not block eligible roots. No SQL constraint names or column identities
are inferred from UMF, and SQL is not parsed in Python.

Algebra `/8` carries each root's closed `requiredInnerJoins` inventory. Every
eligible cut binds back to the same native3 declaration, binding, Foreign Key
and target Key. It uses only Weft-issued projection, predicate, order, join,
template, result-codec and ordinal fragments. The `/3` caller names one root
and Relationship, ordered owner-qualified Field slots, owner-qualified issued
predicate/order IDs, typed values and an optional positive limit. `null` keeps
the root default maximum and its overflow probe; an explicit limit truncates
at that positive bound. A null selection means the issued default root tuple;
an empty selection preserves joined row cardinality and returns one empty
tuple per row.

This slice refuses optional targets, left joins, self joins, multihop joins,
joined Page/Relay, groups, searches, actions and any unsupported relationship
semantics. It admits one selected Relationship per query. Public result
validation freshly prepares from the typed call and verified executor, then
checks artifact/receipt/source/target/algebra/root/Relationship/call pins,
owner-qualified output slots, contiguous native ordinals, exact tagged values,
source-derived value codecs, physical native bounds and row/byte ceilings
before exposing a frame. Its only accepted response envelope is either
`{schema, table}` containing that frame or `{schema, error}` containing one
allowlisted fixed error code; a raw frame must be explicitly placed in the
`table` member. Fixed errors contain only the source schema and an allowlisted
code, with no partial rows. SDK materialization remains the existing typed
Field/Record path.

The same authored Field name on different Records is retained through
owner-qualified source Field references and native columns. The installed
Runtime20/executor11 replay verifies the three required-inner join fixtures
using SDKs emitted by Build30 and local PostgreSQL 18.6. The same-artifact
Batten replay additionally verifies ordinary joined HTTP operations and
Lintel API 5 Record/Node and Relay reads. This evidence covers the recorded
carriers, refusals and target profiles. Additional carriers, broader ORM
operations and managed targets require separate qualification.
[Native SDK evidence](../../04-build/evidence/generated-required-inner-join-v8-runtime20-pg18-20261110/README.md) · [Batten Host evidence](../../../../../batten/docs/helix/04-build/evidence/join8-api5-installed-20261110/README.md)

## Precedence and Compatibility

CONTRACT-067/071/079/081 own existing generator, query, access and lifecycle
behavior. This contract adds generated execution and absence requirements.
Weft's artifact major/minor governs program shape; UMF's package major governs
client/runtime handshake. Unknown major, untrusted receipt, file tamper, source
or binding drift and unsupported minor interval refuse. Rolling old/new
artifacts coexist only when both installed executor and manifest declare the
same compatible interval; active admission never silently changes identity.
The G1 candidate cohort is Weft `0.4.58.dev1`, UMF runtime/build
`0.1.0.dev10`, and executor `0.1.0a2`; these are source candidate identities,
not release or live qualification claims. The prior fixed-query candidate
UMF `0.1.0.dev9` / executor `0.1.0a1` remains byte-immutable and Batten stays
pinned to it until the new cohort passes its wheel, source, native and host
gates. No wheel is republished under an existing version.

## Error Semantics

| Condition | Outcome | Recovery |
| --- | --- | --- |
| Untrusted, tampered, stale or incompatible artifact | `ARTIFACT_REFUSED`; no native call | Rebuild exact source/profile, verify and readmit. |
| Unknown generated node, codec or unsupported composition | `UNSUPPORTED`; no compiler fallback | Build qualified algebra or change call. |
| Current native authority/source mismatch | Existing live denial/refusal | Restore authority or rebuild/readmit. |
| Lost response after possible write | Original-key unknown/uncertain outcome | Observe original key; no fresh-key retry. |

## Examples

```text
Explicit build: UMF source + Weft Rust export -> typed package and trusted receipt.
Ordinary app: typed Query -> generated nodes -> issued fragments/codecs ->
              native guarded execution -> exact result.
Explicit upload: separate bounded compiler -> verified package -> new admission.
```

## Schema Basis

UMF core 0.10 Records, Fields, Keys and Relationships plus `umf.tables` 0.1
declarations remain authority. The manifest is build/transport metadata, not a
second model. Unknown extensions and original source are preserved; selected
unknown meanings refuse. The linked Draft 2020-12 schema checks the envelope
only. Canonical bytes, digest preimages, trust, issued program/codec meaning
and native obligations require verifier checks and separate semantic evidence.
