# Product direction supplied by the founder

## Owner direction: reusable domain-pack loaders (2026-10-09)

Standardize a loader mechanism that can ship with a domain pack. Use the same
loader to build public dataset releases and let end users extend or refresh
their own datasets through cron or another scheduler. This is owner direction
for subsequent framing and design; no loader interface or runtime is delivered
by this note.

The source discussions are the Codex chats
[Find appellate opinion sources](codex://threads/01a122db-05c6-7e43-9404-71089e027eae)
and [Research public-data S&P 500 pack](codex://threads/01a122e0-a9aa-7a91-bae1-1655f10de1b4).
The appellate use case collects newly posted opinions and designated orders
from selected courts, retains PDFs and counsel provenance, and exposes collection
and processing failures. Screening, review emails, duplicate notification
suppression and optional PACER counsel lookup are downstream workflow needs.
Supreme Court docket monitoring remains separately undefined. The company
research use case collects selected SEC filings and financial observations
against a dated company universe, then performs evidence-linked analysis and
digest delivery. Source availability, rights and source-specific access policies
need their own qualification; the chats do not establish a released loader.

### Proposed shared boundary

A pack should distribute or reference an independently versioned loader
companion with its supported source profile, configuration schema, invocation
instructions and runtime dependencies. Preserve FEAT-009 and FR-45's explicit
execution boundary: inspecting/importing pack metadata never executes code or
fetches sources. A consumer explicitly selects and invokes a trusted loader.
UMF owns portable declarations and schema tooling; source acquisition and target
loading remain consumer runtime responsibilities. TableSpec owns its tabular
loading and data tests. The executable packaging and shared runner owner require
design; shipping a companion does not move network execution into the browser
library.

Recommended design scope:

- One finite invocation suitable for local use, cron or managed jobs, with
  explicit source scope, time window, output location and external state location.
  Provide initial backfill, incremental refresh and offline replay of retained
  inputs through the same source profile.
- Separate acquisition of original bytes, deterministic projection into pack
  schemas and publication to a selected target. Retain originals, checksums,
  source/retrieval dates, rights and transformation versions. Emit datasets and
  manifests usable independently of a particular storage backend.
- Stable source identities and explicit document revisions. Retries and repeated
  runs must avoid duplicate records; amendments, corrected postings and changed
  source bytes must remain attributable. Define checkpoint advancement and
  recovery after partial failure before claiming reliable incremental delivery.
- Machine-readable run receipts and scheduler-visible exit status, including
  attempted coverage, completed coverage, failures, retries and unresolved gaps.
  A successful empty poll must remain distinguishable from failed collection.
- Configurable source-policy limits and bounded retries, with coordination across
  workers where required. Credentials are supplied by the invoking environment;
  source profiles declare requirements without distributing secrets.
- Separate ingestion state from extraction/model state and notification state.
  New prompt/model versions can reprocess retained evidence without downloading
  it again; notification receipts support downstream duplicate suppression.
  Email, attorney screening, opportunity scoring and optional paid enrichment
  remain independently invoked workflow stages.

Qualification should demonstrate backfill followed by refresh, unchanged rerun,
amendment, interrupted-run recovery, failed-source coverage and deterministic
offline replay for both appellate and company-filing profiles. Verify exact
original-byte retention and lineage into projected rows. Each support claim must
name loader/runtime/source-profile versions, supported subset and evidence.

Next framing targets are FR-45, FEAT-009 and US-060, followed by a versioned
loader companion contract alongside CONTRACT-052/053 and consumer designs.
Unknowns include executable distribution format, runner ownership, checkpoint
store and concurrency protocol, publication atomicity, first court/source scope,
company universe and rights-cleared release membership. Existing domain-pack
1.0.0 metadata does not acquire executable-loader semantics from this direction;
extension/version compatibility must be decided explicitly.

Source: the project owner's UMF vision supplied on 2026-09-20. This note
preserves framing inputs that sit below the concise [product vision](product-vision.md).
It is source material for subsequent artifacts, not an approved requirements
document or evidence of implemented capabilities.

## Origin and scope

Extract the schema concept from tablespec and broaden it to schemas, contracts,
models, ontologies, APIs, and physical data definitions. The tablespec source
and implementation brief have not yet been inspected.

The product category is **schema interchange fabric**. External messaging
centers on interchange, fidelity, and extensibility. “Universal schema
language” misstates the intended relationship to native systems.

## Candidate ecosystems and vocabularies

The supplied examples include SQL DDL, Protobuf, JSON Schema, OpenAPI,
GraphQL, dbt, Spark, OWL/SHACL, data contracts, application types, graph
schemas, and operational ontologies. These are candidate integration areas,
not a committed support list.

Candidate versioned extension vocabularies include relational, graph,
protobuf, openapi, owl, shacl, authority, lineage, quality, palantir, axon,
and databricks. Exact products, versions, dialects, and vocabulary boundaries
remain to be resolved during research and framing; “Axon” in particular
needs an unambiguous product reference.

Extensions carry semantics with schemas, validation rules, translators, and
fidelity guarantees. They are more than arbitrary metadata. Common concepts
enter the core through demonstrated equivalence rather than speculative
generalization. A document may carry common structural, relational, API,
governance, ontology, and target-specific information simultaneously.

## Eventual product surface

- A specification defining core semantics and the extension mechanism.
- A stable canonical programmatic model.
- Structural and semantic validators.
- An extension software development kit.
- Importers and exporters connecting native systems with UMF.
- Transformations within UMF and conversions across systems.
- Machine-readable fidelity diagnostics.
- A compatibility matrix backed by executable evidence.
- A command-line interface and libraries for build systems, data platforms,
  development environments, and applications.

The supplied initial serialization direction is human-readable YAML,
validated structurally through JSON Schema. Serialization represents UMF;
it does not define its semantic identity. This direction does not imply
that structural validation alone establishes semantic correctness.

## Boundaries to carry into requirements

UMF serves as an interchange layer. It does not replace SQL, Protobuf,
native API definition languages, or ontology systems. A data catalog,
ontology engine, or code generator can consume or produce UMF without
becoming the product itself.

Native round trips must preserve meaning. Cross-system conversions must
distinguish exact preservation, equivalent mapping, approximation,
preservation outside target expressibility, incompatibility, and lack of
support. A retained source concept must never be presented as implemented
target semantics.

Real native schemas and executable semantic round-trip tests are the
quality bar for integrations and the foundation for translation tests.

## Decisions still needed

- First users and the first native ecosystem to support.
- The tablespec repository or source material to inspect.
- Native semantic equivalence criteria, including version and dialect scope.
- Preservation expectations after edits and when a consumer cannot interpret
  an extension.
- How retained information accompanies target output so a return trip remains
  possible without claiming the target itself expresses that information.
- Extension ownership, version compatibility, and fidelity claim boundaries.

This note preserves the original vision input. Subsequent requirements and
bootstrap direction are now captured in the [PRD](../01-frame/prd.md),
[cross-cutting requirements](../01-frame/cross-cutting-requirements.md),
[concerns](../01-frame/concerns.md), and [architecture](../02-design/architecture.md).
A focused source check exists; broader research and TableSpec inspection remain pending.

## Subsequent owner direction: implementation and DDD

Source: the project owner's subsequent instructions on 2026-09-20.

Define the core JSON Schema, then iterate over each proposed extension system:
define its package and JSON Schema, identify representative native examples,
implement round trips and robust sample transforms, and record test evidence.
Promote concepts into core when extensions demonstrate identical semantics.
Completion requires core and extension schemas plus implemented, tested
integrations across the declared inventory. The first spike is only the start;
versions, subsets, and exclusions still qualify every support claim.

The implementation must run in a browser through JavaScript or WebAssembly
(WASM). TypeScript is preferred for simplicity; high performance is not a primary
driver. Bun is the owner's selected default runtime for development and testing.
These choices concern implementation, not the language-neutral meaning of UMF.

Domain-driven design (DDD) should be an early semantic vocabulary, provisionally
`umf.ddd`: `DDD model → UMF core + DDD extension → target projections`. DDD does
not define UMF's universal worldview or execution architecture.

Entity, value type/value object, identity, relationships/references, invariants/
constraints, and namespace/module are candidates for shared concepts. Their
names alone do not justify core promotion. Bounded context, aggregate root and
boundary, domain service, repository, domain event, context map, anti-corruption
layer, and ubiquitous-language terms belong in the DDD vocabulary.

Owner-supplied illustrative notation, not an approved UMF document contract:

```yaml
namespace: sales
definitions:
  Order:
    kind: entity
    identity: order_id
    extensions:
      ddd:
        aggregate_root: true
        bounded_context: sales
        aggregate_members:
          - OrderLine
          - ShippingAddress
  Money:
    kind: value
    extensions:
      ddd:
        value_object: true
```

The omitted member definitions and identity field must be supplied in an
executable fixture. The short `ddd` alias and field names remain illustrative
until a versioned extension contract defines them.

An Order aggregate may project to SQL `orders` and `order_lines` tables, a
document, an Axon subgraph, OpenAPI commands and data transfer objects (DTOs),
or a Palantir Object Type with Actions. These are possible target mappings,
not semantic identities or implemented capabilities. Never assume entity equals
graph node, aggregate equals table, or repository equals API endpoint.

Keep `sales.Customer`, `support.Customer`, and `billing.AccountHolder` distinct.
Explicit context mappings may be partial, directional, or non-invertible; similar
names and structure do not establish equivalence. A bounded context may use a
module/namespace as its carrier while retaining DDD meaning in the extension.

DDD describes domain meaning; core and extensions represent it portably;
bindings describe physical representation; Axon, TableSpec, and other consumers
execute it. Axon can consume DDD semantics without owning their definition.
An early DDD slice should exercise entities, value objects, aggregates, bounded
contexts, domain events, invariants, and context mappings independently of storage.

## Owner clarification: why the metamodel exists

Source: the owner's subsequent 2026-09-20 rationale. Teams routinely need to
build complex systems over data whose shapes may not yet be fully understood.
They need to write transforms, visualize data, generate pipelines and validators,
and extract metadata for dynamic forms, AI-agent context, and human understanding.
These workflows require a machine-readable metamodel with easy programmatic
interaction and interoperability across varied storage implementations, including
ones that do not yet exist.

The metamodel should carry the full superset of competing storage and compute
shapes. In UMF, that means core plus composable semantic vocabularies that retain
native meanings, conflict, and unknown content, not a lowest-common-denominator
type system or an assertion of support for every future implementation. Consumers
must distinguish what is understood, inferred, preserved-only, or unsupported.
The [vision](product-vision.md) and PRD FR-2/FR-41 carry this rationale into
product direction and testable requirements.

## Owner direction: shared schema, ingestion and backend queries

Source: the project owner's 2026-10-04 ecosystem request.

Define schemas in UMF and convert them between source systems using UMF tools.
Use those schemas to define mutable property graphs with Truss, pipelines with
TableSpec, and immutable property graphs with Ashlar. Starting from simple
relationships in an external system, an engineer should be able to write an
importer using TableSpec that loads ordinary Delta tables, Truss, or Ashlar,
then generate queries over each backend from the shared UMF schema.

This is a requested consumer workflow. UMF retains responsibility for schema
meaning and interchange; consumers own data movement, storage, and execution.
The request adds Truss and Ashlar as explicit consumers without removing the
existing Axon direction or requiring DDD semantics for a property graph.
Query generation also needs an authored question and a target binding: a schema
alone does not identify which question to answer.

“Immutable property graph” is owner direction for Ashlar. Its exact update,
revision, deletion and retention behavior requires framing in Ashlar. Delta
storage does not by itself establish immutable graph publication. Likewise,
native foreign keys do not automatically establish authored graph intent.

The [ecosystem inventory](current-state-inventory-ecosystem.md) records the
2026-10-04 source inspection. The complete workflow has no execution evidence.
The source system, dataset, target versions and deployment environment remain
unselected; use synthetic data until a real source and governance are supplied.

### Owner clarification: TableSpec becomes UMF-native first

Source: the owner's subsequent 2026-10-04 instruction. Once UMF is finalized,
port TableSpec to be UMF-native. This is the first integration goal; graph
sinks and portable backend queries follow it.

The proposed interpretation of “finalized” is an explicitly versioned,
conformance-backed UMF consumer contract sufficient for TableSpec, with stable
public operations and migration rules. It is not yet a release decision and
does not claim every candidate ecosystem is finished. The owner may require
a broader finalization gate; that remains an open question.

UMF-native means UMF documents are TableSpec's authoritative schema input and
persisted schema representation. TableSpec reads shared schema semantics from
UMF and keeps pipeline-specific meanings in independently versioned TableSpec
extensions. Its legacy table model may remain a migration/compatibility surface,
but must not become a second authoritative schema definition. Python remains
a viable implementation language; a native port does not imply a language rewrite.

First map the complete TableSpec schema and compiler-consumed metadata to UMF
core, existing vocabularies, or explicit TableSpec extension semantics. This
includes source declarations, ingest casts and update policy, stage-specific
nullability, keys, relationships, derivations, survivorship, validation suites,
quality checks, outputs, provenance, and split-format sidecars. Retaining opaque
source alone cannot satisfy native execution. Concepts that affect an operation
must be understood or cause an explicit refusal.

The port's proposed acceptance gate is: migrate monolithic and split legacy
fixtures with recovery/rollback; author a schema directly in UMF; compile and run
the selected existing pipeline corpus from it; compare canonical rows, generated
artifacts and validation outcomes; preserve unknown content; exercise exact values,
null/absence and failure behavior. A transitional internal compiler view is
acceptable if derived from UMF and verified to retain the required meaning.
Python/TypeScript semantic parity and package/version consumption need a recorded
design before choosing a Python implementation, generated models or a host bridge.

### Proposed sequence after the native port

This sequence is a proposal for subsequent framing/design, not an approved
implementation contract. The native-port finalization gate must reconcile the
the current limitation: UMF has no revision-pinned cross-document resolution or schema comparison; single-document field migration remains separately governed.

1. Frame one shared consumer scenario: Customer → Order → Product through
   property-bearing OrderLine associations. Keep source keys, stable model IDs,
   canonical data identities and physical names separate. Retain source and
   unknown metadata. Pin the schema revision and every interpreted vocabulary.
2. Define explicit mappings from TableSpec's UMF-native pipeline inputs to ordinary
   Delta tables, Truss's accepted generic PostgreSQL catalog layout, and Ashlar's proposed warehouse
   graph profile. Specify scalar encoding, absent/null behavior, edge identity,
   parallel edges, validation and enforcement per target. Reuse existing UMF
   relationships and bindings; introduce consumer extensions only for missing
   meanings. An adapter receipt must account for every selected construct.
3. Prove the TableSpec → ordinary Delta path first. Compile reviewable ingestion
   and query artifacts, execute valid and invalid synthetic cases on a pinned
   native target, and retain the source model and mapping diagnostics. Local
   DuckDB or Spark simulation cannot establish Databricks compatibility.
4. Frame and implement the Truss ingestion API and Ashlar publication contract
   in their own repositories. Replayed input must have defined identity and
   duplicate behavior. Truss writes need transactional semantics; Ashlar reads
   need a named, consistent published revision and explicit retention policy.
5. Define a small shared query representation: typed starts, parameterized
   filters, directed fixed-depth traversal and projected fields. Compile it
   against each binding. Specify bag/set behavior and ordering, preserve exact
   values, and refuse unsupported predicates or paths explicitly. Keep native
   execution and credentials outside UMF's browser library.
6. Demonstrate one importer definition and one question against the three
   targets: “Which products did customer C1 order?” Compare canonical result
   identities, values and multiplicities at an explicitly matched data revision.
   Distinguish running the same query on each backend from federating a single
   query across them; federation is not selected for this first proof.

The acceptance corpus should include an isolated customer, multiple orders for
one product, parallel associations with different quantities, a missing endpoint,
duplicate source identity, explicit null versus absence, an exact decimal, an
unknown property, and an interrupted/replayed import. Query result comparisons
must account for multiplicity rather than hiding differences with `DISTINCT`.

### Placement for the next governed changes

UMF framing should make the native TableSpec consumer requirement explicit and preserve
FEAT-006's existing exclusion of query execution. A new consumer query contract
can govern generation without making UMF a database runtime. Read CONTRACT-001
through CONTRACT-011 and current implementation evidence before extending code.
First select the TableSpec finalization gate and author the native-port feature,
semantic coverage matrix, migration contract and acceptance plan. Truss must frame requirements around its accepted ADR-001/ADR-002 before
implementation. Ashlar must reconcile immutable publication with PRD Q2/Q3/Q7
and its existing schema/query milestone. TableSpec needs tracked native-port and
later sink work under its DDx Beads process before runtime changes.

## Owner direction: shared JavaScript numeric adapter (2026-10-07)

The owner requests shared JavaScript number/bigint admission and conversion for
Truss, Ashlar and TableSpec, using existing integer/decimal token carriers.
Preserve exact decimal spelling, require explicit lossless number conversion,
validate supplied declared ranges and serialize through existing JSON-safe
carriers. JavaScript representations do not become language-independent schema
types. Database transport/storage codecs stay in Truss/Weft; the shared adapter
must remain browser-compatible and add no runtime dependencies.

FR-8/39/41, FEAT-005 IDEAL-08, US-054, CONTRACT-049, TD-054 and STP-054 carry
the governed requirement and checks. Numeric admission does not imply consumer
adoption, new core ideal admission, native database equivalence or float semantics.

### Owner direction: official Python support (2026-10-07)

The owner approves a Python package in DocumentDrivenDX/umf containing shared
Pydantic models and reusable schema validation, extension registration and
serialization. Canonical JSON Schemas remain owned by UMF. TableSpec owns its
extension models, schemas and execution policy in its own repository; those
must not be moved into UMF core. Python and JavaScript share versioned structural
contracts and conformance cases. TableSpec consumes the official Python package
and derives its compiler view from shared documents, retaining legacy I/O for
explicit compatibility and migration. Unknown content survives; execution of
uninterpreted relevant semantics refuses. Package publication requires a concrete
release decision and must not be inferred from a format version.

## Owner direction: in-browser schema browser (2026-10-08)

UMF should include an in-browser schema browser tool. The owner's first use
case is to better document the on-disk structures used by Ashlar and Truss.
This adds a human-facing product surface to PRD FR-39/FR-41's browser execution
and metadata consumer direction. Implementation evidence remains to be established.

### Proposed first slice and acceptance criteria

Frame a read-only inspection and documentation slice using versioned UMF
descriptions of representative Ashlar and Truss disk structures. Read-only is
a proposed initial boundary; eventual editing remains open.

- Users can open the selected schemas in a real browser, navigate structures
  and references, and inspect supplied fields, types, constraints, keys,
  relationships and descriptions.
- Physical layouts and encodings remain distinguishable from logical graph
  meaning. Documentation identifies source, revision and format version;
  descriptions do not imply runtime enforcement.
- Unknown extension content remains inspectable. Declared, inferred,
  preserved-only and unsupported meaning are visibly distinguished, including
  relevant validation and fidelity diagnostics.
- Both repositories supply representative fixtures and source references.
  Maintainers can trace displayed documentation to those definitions;
  incomplete descriptions identify their gaps explicitly.
- Browser verification exercises both fixture sets, an unknown extension and
  an unresolved reference, without a mandatory schema-processing server.
  Inspection must not alter loaded content.

### Dependencies and unresolved choices

Inspect current Ashlar and Truss storage contracts and implementations before
selecting the corpus; the 2026-10-04 ecosystem inventory is historical and
does not establish present disk formats. Determine whether inputs are existing
UMF documents, native schemas requiring adapters, or new UMF descriptions of
implementation structures. Data-instance inspection and backend query execution
are separate scope decisions.

File loading, navigation layout, documentation export, hosting, supported
versions and editing remain open. The request does not change the selected
TableSpec-native integration priority; browser scheduling remains unplaced.

Next framing work: update the PRD, add a browser feature/story and define the
two-repository corpus. Architecture/design and a browser acceptance plan follow.
Read CONTRACT-001 through CONTRACT-011 and current implementation evidence
before extending code. Ashlar and Truss own their storage contracts; UMF owns
the shared browser tool.

### Owner clarification: build the microsite explorer (2026-10-08)

The owner directs implementation now and selects a browsable schema explorer
for all domain packs as an addition to the existing microsite. Domain-pack
creation proceeds in a separate chat. The browser consumes pack metadata and
schemas without owning generators or changing pack definitions. The earlier
Ashlar/Truss documentation use case remains applicable when those schema
assets become available. The microsite implementation and scoped verification
are documented in [its build notes](../05-deploy/microsite/README.md).

## Owner direction: domain-pack catalog (2026-10-08)

A domain pack contains schemas representing a domain and sufficient declared
consumer tooling to generate datasets at different scales. UMF owns the schemas
and schema-generation tooling; TableSpec owns data generation and testing,
including CSV ZIP output and loading. Packs remain portable metadata with
references to trusted consumer implementations. They do not execute arbitrary
code by being read.

The owner requests plans for legal, medical, commerce/procurement, supply
chain/logistics, cybersecurity/IT operations, manufacturing/maintenance,
banking/payments, education, transit/mobility, real estate/property operations,
energy/utilities, HR/recruiting, MarTech, construction, ecology/water management, and archaeology.
This selects planning scope; scheduling and release readiness require their
own evidence. Official published examples should ground packs where available.

The ecology motivation is a Synaptiq partner's watershed-analysis, river-quality,
entomology and fishing work. A US freshwater watershed is a provisional planning
assumption; no geography, partner dataset or scientific calibration is selected.
Source models and a proposed unified observation shape are captured in SD-024.
Preserve native meanings, source versions, unresolved identity matches, sampling
methods/effort and scientific comparability limits.

See [the domain-pack roadmap](../01-frame/domain-pack-roadmap.md) for placement,
shared feature and individual feature/story plans.


### Owner addition: archaeology

The owner adds an archaeology domain pack grounded where possible in Madaba
Plains Project published material. Requested scope includes field reports,
photos, maps, square drawings, object drawings, pottery analysis, soil analysis
and fauna analysis. FEAT-025/US-076 and SD-025 preserve excavation context,
material/sample provenance, evidence associations and competing interpretations.
Open Context project metadata, the project manual and publication inventory
provide source candidates; exact downloadable record/media coverage remains
explicitly unverified until a bounded fixture inventory is completed.

### Owner direction: public-dataset schema packs (2026-10-08)

The owner accepts the recommended first wave: NYC TLC yellow taxis, MovieLens,
NOAA GHCN Daily and GTFS Schedule. UMF owns the schema packs under FR-45 and
CONTRACT-052. Select bounded, documented profiles and preserve native codes,
missing-value conventions, units, temporal meanings and source provenance.
The schema explorer must discover them through its existing catalog path.
Dataset ingestion and generators remain consumer-owned. An agency feed for
GTFS, checksum-pinned row snapshots and additional TLC trip families remain open.

### Owner direction: ontology-aware schema explorer (2026-10-08)

The owner accepts ontology-specific pack navigation, structured record pages
with properties/identity/incoming and outgoing relationships, an interactive
relationship map, and repair of duplicate standalone ontology entries. Existing
URLs must resolve to pack-owned entries without losing selected definitions.
Show only declared UMF meaning; inheritance, equivalence and native ontology
reasoning are not inferred. Table/record links use CONTRACT-053's explicit
record-to-table identity convention within the same pack/version.


## Praxis request: typed SDK joins and aggregates (2026-10-15)

Source: owner-supplied Praxis feature request in this chat. Capture status:
accepted capability; the first implementation has scoped execution evidence. Praxis hosts first-party apps in a Databricks App,
with each app owning tables declared in UMF in its own PostgreSQL 18 schema.
Prebill needs report reads and totals; named statements are the current stopgap.
The SDK was located in checkout `39bf/umf`, subsequently archived as source snapshot `8c9d0fb6`; its implementation foundation is restored here.

### Required outcome

- Typed relationship walks, such as `Order.objects.join(Order.c.customer)`,
  with inner and left joins and typed `into(Projection)` results spanning records.
  Support joined-column filters, ordering and keyset paging, retaining the
  existing page-size cap (numeric cap requires the governing SDK artifact).
  Declare a maximum join depth and enforce it during catalog build.
- Follow only UMF-declared relationships within the app's own schema. Declared
  relationships alone do not prove schema confinement: validate every resolved
  endpoint and physical binding against the app schema during catalog build.
- Typed count, sum, avg, min and max, grouping on one or more declared columns,
  preserving exact Decimal results. Having-style aggregate filters are requested
  if inexpensive; supported operators and cost remain a design decision.
- Permit declared, reviewed SQL for shapes beyond the DSL: fixed at build time,
  compiled through Weft into the checked-in catalog, bound parameters only,
  read-only transaction, per-call timeout and row cap. Unsupported target shapes
  must refuse during build, with no runtime fallback. Read-only SQL admission
  must address callable side effects; read-only transaction mode alone does
  not establish that arbitrary SQL is safe.
- Every read uses the caller's own connection from the per-user pool and the
  caller's role, including all joined scans and aggregate inputs. Preserve
  Praxis-generated row-level security (RLS) policies from UMF row scope; require
  no principal switching, privileged execution or bypass. Acceptance must prove
  role isolation on all participating tables, including left joins and totals.
- Qualify PostgreSQL 18 and Lakebase separately; older PostgreSQL versions do
  not satisfy this request. Pin the Lakebase service/version profile during
  qualification. Require no functions, views or triggers in the app schema.
- Extend the reported 12-error typing prototype for ty, pyright and mypy:
  wrong joined column, incompatible projection, left-join nullable value misuse,
  invalid aggregate input and invalid grouping. Include positive cases, exact
  Decimal decoding, null/empty-set results and full generated-package checks.
- Per-call timeout and typed `TimedOut` cover joins, aggregates and reviewed SQL.
  Row caps bound returned rows, while timeout also bounds aggregate execution.

### Proposed choices and unresolved delivery dependencies

Owner-selected bound (2026-10-15): at most **three relationship edges per query** (also
bounding each root-to-record path to three), rejected during catalog build.
Include row-multiplying joins in projection/paging tests; stable keyset ordering
must identify joined result rows, rather than assume the root key is unique.
The owner accepted this limit and reviewed-SQL-first sequencing on 2026-10-15.
[FR-53 reporting amendment](../01-frame/prd.md#praxis-reporting-amendment--2026-10-15) requires them; qualification remains scoped to the linked evidence.

Prefer reviewed-SQL aggregate support first to unblock Prebill's existing named
statement shapes; native aggregate DSL follows. Typed relationship joins remain
part of the requested first target milestone. The escape hatch still requires
compiler admission, typed parameter/result declarations and target qualification.

The latest requirements were located in checkout `20bc/umf`: WR-B7 owns schema-neutral search-path binding and WR-A14 owns relationship joins. Its US-081-AC9 requires the full generated commerce package, including actions, to pass ty, pyright and mypy on Python 3.11. Joins added to that package are covered; negative misuse tests remain a separate obligation.

The 2026-10-15 implementation milestone delivers the first scoped PostgreSQL 18 read path: generated to-one joins, reviewed aggregate SQL, caller-role RLS, nullable joined keyset paging and typed timeouts. The full generated package and 19 misuse cases pass all three checkers on Python 3.11. Lakebase 18 compilation is checked, but no Lakebase service endpoint was available for native execution. No service delivery date or broader native compatibility is asserted. See the execution evidence for remaining subsets and exact versions.

## Owner direction: generated typed persistence substrate

The owner requested design-time UMF-to-Python generation for typed persistence on
PostgreSQL and Spark SQL / Unity Catalog, owned in the UMF repository, with Truss
and Ashlar as adopters. After an independent review the owner directed a broader
schema-first data access SDK:

- typed models;
- a precompiled, expression-first query and search DSL with no string column
  references;
- typed action clients;
- execution on raw tables through the host platform's native SQL interface
  (Postgres, Lakebase, Unity Catalog/Spark SQL) and on Truss and Ashlar through
  their own protocols.

This direction authorizes specification work, not implementation, migrations or
production adoption.

[FEAT-028](../01-frame/features/FEAT-028-typed-model-generation.md) to FEAT-031
frame the proposal. It does not displace the TableSpec-first integration priority.
