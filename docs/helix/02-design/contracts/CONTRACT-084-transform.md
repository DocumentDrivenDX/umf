---
ddx:
  id: CONTRACT-084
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

# CONTRACT-084: Declarative medallion transform metadata (`umf.transform`)

**Type:** schema/boundary contract. **Version:** `umf.transform` `0.1.0` over core `0.10.0`.
**Status:** draft.

## Purpose

Define a cleanroom, domain-independent UMF `0.10.0` extension (`umf.transform`) for
declaring medallion-stage ingestion, source binding, cast/parse recipes, and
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
| Declarative medallion transform | `umf.transform` (`0.1.0`, this contract) | Declarative stage (`raw` \| `ingested` \| `curated` \| `gold`), source format/reference, ingestion mode/rules, dependencies, output target, explicit parse/cast recipes, element derivations & survivorship | Compiling or executing Spark/Delta/SQL pipelines, storing literal credentials, display rendering |
| Transform compiler & runner | `DocumentDrivenDX/umf-transform` | Compiling `umf.transform` declarations into executable jobs, resolving secret references at runtime, executing ingestion/merge/survivorship | Defining UMF metamodel semantics or mutating authored UMF source authority |
| Interactive query compiler | `weft` | Lowering UMF-bound queries to logical plans and target SQL dialects (Truss/Ashlar) | Batch medallion ingestion, file-source landing, ETL survivorship orchestration |
| Legacy interchange | `umf.tablespec` (`0.1.0`, CONTRACT-030) | Lossless import/edit/export of legacy monolithic and split TableSpec v1.0 documents | Canonical 0.10+ medallion transform authority |

`umf.transform` does NOT claim runtime execution or compiler qualification; this
package validates structural wire conformance and preserves unknown vocabularies.

## Normative Surface

### Registration and scopes

A document declares `"umf.transform": { "version": "0.1.0" }` under
`vocabularies`. Payloads attach under `extensions["umf.transform"]` at either
`module` scope or `element` scope, never `document` scope.

### Module-scope payload

Module-scope transform metadata MUST carry `stage` and MUST NOT carry
element-only keys (`castFormat`, `fallbackFormats`, `derivation`):

| Member | Required | Shape & Rules |
| --- | --- | --- |
| `stage` | Yes | `"raw"` \| `"ingested"` \| `"curated"` \| `"gold"`. |
| `source` | No | `{ kind, location?, pattern?, secretReference?, delimiter?, header?, encoding?, projection? }`. `kind` is `"delimited"` \| `"parquet"` \| `"json"` \| `"jdbc"`. Credentials MUST be passed via `secretReference` (an opaque reference string or `{ provider?, scope?, key?, reference? }` object), never literal passwords, tokens, or connection secrets. |
| `ingestion` | No | `{ mode, keyFields?, exclusionRules?, postUpsertRules?, partitionBy? }`. `mode` is `"append"` \| `"overwrite"` \| `"merge"`. `keyFields` lists local field IDs or `{ module, element }` refs. |
| `dependencies` | No | Array of module IDs or `{ module, element?, role? }` references identifying upstream dependencies. |
| `output` | No | `{ format?, tableName?, schemaName? }` naming the declared stage output target. |

### Element-scope payload

Element-scope transform metadata MUST carry at least one of `castFormat`,
`fallbackFormats`, or `derivation`, and MUST NOT carry module-only keys
(`stage`, `source`, `ingestion`, `dependencies`, `output`):

| Member | Required | Shape & Rules |
| --- | --- | --- |
| `castFormat` | No | Explicit parse/cast recipe for input text-to-value conversion, either a pattern string or `{ pattern, dialect?, version?, locale?, timezone?, failurePolicy? }` (`failurePolicy`: `"reject"` \| `"null"` \| `"retain"`). |
| `fallbackFormats` | No | Ordered array of `castFormat` recipes tried after `castFormat` according to compiler policy. |
| `derivation` | No | `{ expression?, candidates?, joinVia?, survivorship? }`. `candidates` items require `sourceRef` (field ID or `{ module, element }`) and allow optional `priority` (`integer >= 0`) and `condition`. `survivorship` requires `strategy` (`"first_non_null"` \| `"latest"` \| `"highest_priority"` \| `"coalesce"` \| `"custom"`) and allows `orderBy` and `priorityOrder`. |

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

- Invalid `stage`, invalid `source.kind`, invalid `ingestion.mode`, invalid
  `survivorship.strategy`, missing required members (`stage` on module, `kind`
  on `source`, `mode` on `ingestion`, `sourceRef` on candidate, `strategy` on
  `survivorship`), or mixing module and element members on the same payload MUST
  fail structural validation.
- Placing `umf.transform` at `document` scope MUST fail `EXTENSION_SCOPE`
  validation. Binding `module`-shape payloads exclusively to `module` scope and
  `element`-shape payloads exclusively to `element` scope is enforced by
  semantic validators and `umf-transform` (structural schema alone validates
  both shapes under `scopes: ["module", "element"]`).
- Unregistered `umf.transform` vocabularies or mismatched versions fail normal
  registry validation without modifying source documents.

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
