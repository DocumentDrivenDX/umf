---
ddx:
  id: CONTRACT-086
  type: contract
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: CONTRACT-001
      kind: informed_by
    - id: CONTRACT-030
      kind: informed_by
    - id: CONTRACT-050
      kind: informed_by
    - id: CONTRACT-081
      kind: informed_by
    - id: CONTRACT-085
      kind: references
---

# CONTRACT-086: Declarative medallion transform metadata (`umf.transform`)

**Type:** schema/boundary contract. **Version:** `umf.transform` `0.2.0` over core `0.10.0`
(see [Versions](#versions) for the changes from `0.1.0`).
**Status:** draft.

## Purpose

Define a cleanroom, domain-independent UMF `0.10.0` extension (`umf.transform`) for
declaring medallion-stage ingestion, source binding, model shape (base relation,
joins, filter, grouping, materialization, foreign keys), cast/parse recipes, and
multi-source element derivations without coupling logical UMF schemas to any
pipeline runner, legacy TableSpec v1.0 layout, or runtime execution engine.

## Scope and Boundaries

UMF `0.10.0` core owns logical module/record/field definitions, scalar value
families, nullability, cardinality, keys, and relationships. Extension packages
carry orthogonal metadata without altering core meanings:

| Layer | Owner | Responsibility | Out of Scope |
| --- | --- | --- | --- |
| Core schema & types | `umf` core (`0.10.0`, CONTRACT-001 / CONTRACT-080) | Logical modules, records, fields, scalar families, keys, relationships, unknown-content preservation | Physical storage, pipeline stages, SQL lowering, job execution |
| Operational table lifecycle | `umf.tables` (`0.1.0`, CONTRACT-081) | Typed table DDL, native constraints, RLS policies, seed sets, migrations, deployment receipts | Medallion ingestion staging, multi-source survivorship, batch ETL orchestration |
| Declarative medallion transform | `umf.transform` (`0.2.0`, this contract) | Declarative stage (`raw` \| `ingested` \| `curated` \| `gold`), source format/reference, ingestion mode/rules, dependencies, output target, model shape (node ID, base relation, joins, filter, grouping, column overrides, materialization, foreign keys), explicit parse/cast recipes, element source columns, expressions, derivations & survivorship, retained legacy TableSpec annotations | Compiling or executing Spark/Delta/SQL pipelines, storing literal credentials, display rendering |
| Transform compiler & runner | `DocumentDrivenDX/umf-transform` | Compiling `umf.transform` declarations into executable jobs, resolving secret references at runtime, executing ingestion/merge/survivorship | Defining UMF metamodel semantics or mutating authored UMF source authority |
| Interactive query compiler | `weft` | Lowering UMF-bound queries to logical plans and target SQL dialects (Truss/Ashlar) | Batch medallion ingestion, file-source landing, ETL survivorship orchestration |
| Legacy interchange | `umf.tablespec` (`0.1.0`, CONTRACT-030) | Lossless import/edit/export of legacy monolithic and split TableSpec v1.0 documents | Canonical 0.10+ medallion transform authority |

`umf.transform` does NOT claim runtime execution or compiler qualification; this
package validates structural wire conformance and preserves unknown vocabularies.

## Normative Surface

### Registration and scopes

A document declares `"umf.transform": { "version": "0.2.0" }` under
`vocabularies`. Payloads attach under `extensions["umf.transform"]` at either
`module` scope or `element` scope, never `document` scope.

### Module-scope payload

Module-scope transform metadata MUST carry at least one of `stage`, `role`, or
`layer`, and MUST NOT carry element-only keys (`castFormat`, `fallbackFormats`, `derivation`, `sourceColumn`,
`expression`):

| Member | Required | Shape & Rules |
| --- | --- | --- |
| `stage` | One of `stage`, `role`, `layer` | `"raw"` \| `"ingested"` \| `"curated"` \| `"gold"`. |
| `role`, `layer` | One of `stage`, `role`, `layer` | Aliases of `stage` with the same values. When more than one is present, `stage` wins, then `role`, then `layer`; the others are ignored. |
| `source` | No | `{ kind, location?, pattern?, secretReference?, delimiter?, header?, encoding?, projection?, relation?, orderBy?, external? }`. `kind` is `"delimited"` \| `"parquet"` \| `"json"` \| `"jdbc"`. Credentials MUST be passed via `secretReference` (an opaque reference string or `{ provider?, scope?, key?, reference? }` object), never literal passwords, tokens, or connection secrets. `relation` (nonempty string) names the landed relation the stage reads; `orderBy` (array of nonempty column names) ranks duplicate rows when a stage keeps one row per key, keeping the row with the greatest values; `external` (boolean) says whether `relation` is produced outside the declared pipeline. `mode` is `"snapshot"` \| `"incremental"` \| `"merge"`, where `"merge"` means `"incremental"`. An incremental stage with a primary key keeps one row per key, ranked by `orderBy`. `source.mode` takes precedence over `ingestion.mode`, and `source.orderBy` over `ingestion.orderBy`. Without either, compilers use `"snapshot"` and `["_load_ts"]`. |
| `ingestion` | No | `{ mode, keyFields?, exclusionRules?, postUpsertRules?, partitionBy?, orderBy? }`. `mode` is `"append"` \| `"overwrite"` \| `"merge"`. `keyFields` lists local field IDs or `{ module, element }` refs. `orderBy` (array of nonempty column names) has the meaning of `source.orderBy`, which takes precedence over it. |
| `dependencies` | No | Array of module IDs or `{ module, element?, role? }` references identifying upstream dependencies. |
| `output` | No | `{ format?, tableName?, schemaName? }` naming the declared stage output target. |
| `tableName` | No | Nonempty string; shorthand for `output.tableName`, which takes precedence over it. Without either, compilers use the record's name in lower case. |
| `survivorship` | No | Stage-level survivorship `{ strategy?, partitionBy?, orderBy?, rules? }`. `strategy` is a nonempty string (compilers default to `"coalesce"`); `partitionBy` and `orderBy` are arrays of nonempty SQL expressions. `rules` is an array of `{ column, sources?, default? }`: `column` (required) names a field of this stage, `sources` is an ordered array of nonempty SQL expressions, and `default` is a nonempty SQL expression. A rule projects its field as `COALESCE(sources..., default)` (a single expression when only one is given), in place of the field's `expression`, `sourceColumn` or name. See [Two survivorship levels](#two-survivorship-levels). |
| `nodeId` | No | Nonempty string naming the model in a compiled pipeline (for example a dbt model name). Other modules' `baseTable`, `joins[].table`, `dependencies` and `foreignKeys[].referencesTable` may name a model by `nodeId` or by `output.tableName`. In one compiled set of documents, every name another module can use for a model (nodeId or output.tableName) belongs to exactly one model, ignoring case. Compilers derive a default when it is absent. |
| `baseTable` | No | Nonempty string naming the upstream model the stage selects from (by `output.tableName` or `nodeId`). |
| `baseAlias` | No | Nonempty string alias for `baseTable`, used by `joins[].on`, `where`, `groupBy` and element expressions. |
| `joins` | No | Ordered array of `{ table, alias?, joinType?, on? }`. `table` (required) names an upstream model as `baseTable` does; `alias` is a nonempty string. `joinType` is `"INNER"` \| `"LEFT"` \| `"RIGHT"` \| `"FULL"` \| `"CROSS"`; compilers default to `"LEFT"`. `on` is a nonempty SQL boolean expression. It is REQUIRED unless `joinType` is `"CROSS"`, and MUST be absent for `"CROSS"`. UMF reads YAML 1.2, where a bare `on` key is a string; YAML 1.1 readers (for example PyYAML) read it as boolean `true`, so authors SHOULD quote the `"on"` key. |
| `where` | No | Nonempty SQL boolean expression filtering the stage's rows. |
| `groupBy` | No | Array of nonempty SQL expressions grouping the stage's rows. |
| `columns` | No | Array of per-field overrides `{ name, sourceColumn?, expression?, castFormat?, fallbackFormats? }`, matched to fields by element `name`. `name` is required. The other members have the element-scope meanings below and take precedence over the matching element's own payload. |
| `materialization` | No | Nonempty string naming how the stage output is materialized (for example `"table"`, `"view"`, `"incremental"`, `"streaming_table"`). Interpretation and defaults belong to the compiler and target. |
| `foreignKeys` | No | Array of `{ column, referencesTable, referencesColumn, crossPipeline? }`. `column` names a field of this stage; `referencesTable` names a model as `baseTable` does; `referencesColumn` names its column. `crossPipeline` (boolean) marks a target outside the compiled pipeline, so compilers emit no referential check for it. Core `relationships` remain the authored association; this member declares a checkable reference between compiled stages. |
| `legacyTableSpec` | No | Native TableSpec v1.0 annotations retained, uninterpreted, by a migrator: `{ domainTypes?, domainTypeDefinitions? }` with at least one member. `domainTypes` maps a column name to its native `domain_type` string; `domainTypeDefinitions` maps a domain type name to its definition object copied from the domain registry. Neither member establishes a core `semanticTypes` reference ([CONTRACT-078](CONTRACT-078-semantic-types.md)) or any validation rule. |

### Element-scope payload

Element-scope transform metadata MUST carry at least one of `castFormat`,
`fallbackFormats`, `derivation`, `sourceColumn`, or `expression`, and MUST NOT
carry module-only keys (`stage`, `role`, `layer`, `source`, `ingestion`,
`dependencies`, `output`, `tableName`, `survivorship`, `nodeId`, `baseTable`,
`baseAlias`, `joins`, `where`, `groupBy`, `columns`, `materialization`,
`foreignKeys`, `legacyTableSpec`):

| Member | Required | Shape & Rules |
| --- | --- | --- |
| `castFormat` | No | Explicit parse/cast recipe for input text-to-value conversion, either a pattern string or `{ pattern, dialect?, version?, locale?, timezone?, failurePolicy? }` (`failurePolicy`: `"reject"` \| `"null"` \| `"retain"`). |
| `fallbackFormats` | No | Ordered array of `castFormat` recipes tried after `castFormat` according to compiler policy. |
| `sourceColumn` | No | Nonempty string naming the column of the stage's input relation that the field is read (and cast) from, when it differs from the field name. |
| `expression` | No | Nonempty SQL expression string computing the field; shorthand for `derivation.expression` when it is a string. When several are present, compilers use `columns[].expression` (module scope), then element `expression`, then `derivation.expression`. |
| `derivation` | No | `{ expression?, candidates?, joinVia?, survivorship? }`. `candidates` items require `sourceRef` (field ID or `{ module, element }`) and allow optional `priority` (`integer >= 0`) and `condition`. `survivorship` requires `strategy` (`"first_non_null"` \| `"latest"` \| `"highest_priority"` \| `"coalesce"` \| `"custom"`) and allows `orderBy` and `priorityOrder`. |

### Two survivorship levels

`survivorship` appears at two levels with different shapes, and each is valid
only at its own level:

- **Stage level**: module-scope `survivorship` (`moduleSurvivorshipSpec`). Its
  `rules` say how a curated or gold stage computes named fields from several
  upstream expressions. `orderBy` is an array.
- **Field level**: `derivation.survivorship` at element scope
  (`survivorshipSpec`). It declares one field's policy over its `candidates`,
  with `strategy` from a closed set and `orderBy` as a single string.

A stage-level rule for a field takes precedence over that field's own
`expression`, `sourceColumn` or name when a compiler projects the field. The
`umf-transform` compiler implements stage-level `rules` only; it records
`strategy`, `partitionBy`, `orderBy` and field-level `derivation.survivorship`
without lowering them.

### Format separation (CONTRACT-050)

In accordance with [CONTRACT-050](CONTRACT-050-format-separation.md),
`castFormat` and `fallbackFormats` declare **input parsing/casting** recipes
only. They MUST NOT be conflated with display/rendering formats, documentation
examples, structural regex constraints, or `allowedValues` enumerations, and
their presence does not mutate the core `scalarType` of the containing Element.

### Unknown-content preservation

Schemas use `additionalProperties: true` across module, element, and nested
configuration objects. Unknown members and sibling vocabulary extensions
round-trip through UMF JSON and YAML without stripping or silent promotion.
Downstream compilers (`umf-transform`) MUST refuse or report unsupported
unknown members explicitly rather than ignoring them silently.

## Error Semantics

- Invalid `stage`, `role` or `layer`, invalid `source.kind`, invalid
  `source.mode`, invalid `ingestion.mode`, invalid field-level
  `survivorship.strategy`, invalid `joins[].joinType`, missing required members
  (one of `stage`, `role` or `layer` on module, `column` on a stage-level
  survivorship rule, `kind` on `source`, `mode` on `ingestion`, `sourceRef` on
  candidate, `strategy` on field-level `survivorship`, `table` on a join, `name` on a
  `columns` entry, `column`/`referencesTable`/`referencesColumn` on a foreign
  key), a join other than `"CROSS"` without a nonempty `on`, a `"CROSS"` join
  with `on`, or mixing module and element members on the same payload MUST fail
  structural validation.
- Placing `umf.transform` at `document` scope MUST fail `EXTENSION_SCOPE`
  validation. Binding `module`-shape payloads exclusively to `module` scope and
  `element`-shape payloads exclusively to `element` scope is enforced by
  semantic validators and `umf-transform` (structural schema alone validates
  both shapes under `scopes: ["module", "element"]`).
- Unregistered `umf.transform` vocabularies or mismatched versions fail normal
  registry validation without modifying source documents.

## Versions

`0.2.0` adds optional members only: module-scope `role` and `layer` (aliases of
`stage`, which is no longer the only way to satisfy the stage requirement),
`tableName`, `survivorship`, `nodeId`, `baseTable`, `baseAlias`, `joins`,
`where`, `groupBy`, `columns`, `materialization`, `foreignKeys` and
`legacyTableSpec`; `source.relation`, `source.orderBy`, `source.external`,
`source.mode` and `ingestion.orderBy`; element-scope `sourceColumn` and `expression`, which also
satisfy the element payload's "at least one member" rule. Apart from
`legacyTableSpec`, which `umf-transform migrate-tablespec` writes, these are the
members the `umf-transform` compiler already read through `additionalProperties`
under `0.1.0`. A `0.1.0` payload validates unchanged under `0.2.0` unless it used one
of these names with a different shape, or placed one at the other scope.
Package version selection is exact (CONTRACT-001): a document must declare
`0.2.0` to have these members checked, and a document that still declares
`0.1.0` needs the `0.1.0` package registered.

## Examples

Module-level raw ingestion declaration:

```json
{
  "stage": "raw",
  "source": {
    "kind": "delimited",
    "location": "s3://example-bucket/landing/",
    "pattern": "*.csv",
    "secretReference": { "scope": "ingest-secrets", "key": "landing-ro" },
    "delimiter": ",",
    "header": true,
    "encoding": "utf-8",
    "projection": ["order_id", "ordered_on", "amount"]
  },
  "ingestion": {
    "mode": "merge",
    "keyFields": ["order_id"],
    "partitionBy": ["ordered_on"]
  },
  "output": {
    "format": "delta",
    "schemaName": "ingested",
    "tableName": "orders"
  }
}
```

Module-level gold model shape:

```json
{
  "stage": "gold",
  "nodeId": "gold_customer_orders",
  "output": { "tableName": "customer_orders" },
  "baseTable": "customers",
  "baseAlias": "c",
  "joins": [
    { "table": "orders", "alias": "o", "joinType": "LEFT", "on": "c.customer_id = o.customer_id" }
  ],
  "where": "c.active",
  "groupBy": ["c.customer_id"],
  "materialization": "view",
  "foreignKeys": [
    { "column": "customer_id", "referencesTable": "customers", "referencesColumn": "customer_id" }
  ]
}
```

Element-level source column and expression:

```json
{ "sourceColumn": "ORDER_TOTAL" }
```

```json
{ "expression": "COUNT(o.order_id)" }
```

Element-level parse recipe and survivorship derivation:

```json
{
  "castFormat": {
    "pattern": "yyyy-MM-dd",
    "dialect": "spark-datetime",
    "failurePolicy": "reject"
  },
  "fallbackFormats": [
    { "pattern": "MM/dd/yyyy", "dialect": "spark-datetime" }
  ],
  "derivation": {
    "candidates": [
      { "sourceRef": { "module": "src_a", "element": "ordered_on" }, "priority": 1 },
      { "sourceRef": { "module": "src_b", "element": "ordered_on" }, "priority": 2 }
    ],
    "survivorship": {
      "strategy": "highest_priority",
      "priorityOrder": ["src_a", "src_b"]
    }
  }
}
```
