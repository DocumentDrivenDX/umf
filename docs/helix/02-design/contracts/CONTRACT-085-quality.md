---
ddx:
  id: CONTRACT-085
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
    - id: CONTRACT-084
      kind: references
---

# CONTRACT-085: Declarative data-quality metadata (`umf.quality`)

**Type:** schema/boundary contract. **Version:** `umf.quality` `0.1.0` over core `0.10.0`.
**Status:** draft.

## Purpose

Define a cleanroom, domain-independent UMF `0.10.0` extension (`umf.quality`) for
declaring data-quality expectations, baseline provenance, and generic
contextual nullability maps across UMF-consuming platforms (`umf-transform`,
`batten`, `ashlar`, and `ux-builder-studio`), with runtime execution owned by
`umf-quality` (in `DocumentDrivenDX/umf-transform`).

## Scope and Boundaries

| Layer | Owner | Responsibility | Out of Scope |
| --- | --- | --- | --- |
| Core schema & types | `umf` core (`0.10.0`, CONTRACT-001 / CONTRACT-080) | Ideal element `nullability`, `scalarType`, `facets`, `allowedValues`, `keys`, unknown-content preservation | Quality suite scheduling, expectation execution, contextual override resolution |
| Declarative quality metadata | `umf.quality` (`0.1.0`, this contract) | Structural schema and semantics for `expectations`, element-level `contextualNullability`, and optional `baseline` metadata | Expectation evaluation, profiling, alerting, native SQL/Spark enforcement |
| Quality execution engine | `umf-quality` (in `DocumentDrivenDX/umf-transform`) | Compiling and executing expectations by stage/severity, evaluating baseline drift, resolving context-specific nullability | Redefining UMF core types or mutating authored UMF source authority |
| Host consumers | `umf-transform`, `batten`, `ashlar`, `ux-builder-studio` | Authoring, inspecting, surfacing, and routing `umf.quality` metadata alongside UMF models | Embedding domain-specific keys or inferring unauthored enforcement guarantees |
| Legacy interchange | `umf.tablespec` (`0.1.0`, CONTRACT-030) | Lossless preservation of legacy TableSpec v1.0 expectations and domain-specific column flags | Canonical 0.10+ quality suites |

Declarative quality expectations MUST NOT be treated as database or core schema
enforcement unless an independent runtime receipt establishes that enforcement.

## Normative Surface

### Registration and scopes

A document declares `"umf.quality": { "version": "0.1.0" }` under
`vocabularies`. Payloads attach under `extensions["umf.quality"]` at `module`
or `element` scope, never `document` scope. A payload MUST contain at least one
of `expectations`, `contextualNullability`, or `baseline`.

### Expectations

`expectations` is an array of expectation objects usable at `module` scope
(cross-field / dataset expectations) or `element` scope (field-level
expectations):

| Member | Required | Shape & Rules |
| --- | --- | --- |
| `id` | Yes | Non-empty string identifying the expectation within its owning module or element. |
| `expectationType` | Yes | Non-empty string naming the expectation kind (e.g., `"expect_column_values_to_not_be_null"`). |
| `kwargs` | Yes | JSON object carrying typed arguments for `expectationType`. |
| `stage` | No | `"raw"` \| `"ingested"` \| `"curated"` \| `"any"`. |
| `severity` | No | `"info"` \| `"warning"` \| `"error"` \| `"critical"`. |
| `tags` | No | Array of non-empty classification strings. |
| `description` | No | Human-readable explanation string. |
| `meta` | No | Arbitrary JSON object for tool/author annotations. |

### Contextual nullability (element scope)

`contextualNullability` is an **element-level** generic map
(`Record<string, boolean>`) mapping an arbitrary non-empty context identifier to
whether `null` is permitted in that context (`true` = nullable, `false` =
non-nullable).

- Context keys are strictly domain-independent and consumer-defined (for example,
  `"batch_ingest"`, `"curated_snapshot"`, `"api_create"`, `"export_csv"`).
- `umf.quality` MUST NOT prescribe or bake in industry-, sector-, or
  line-of-business-specific context keys.
- `contextualNullability` does not alter core `Element.nullability`; it supplies
  context-indexed nullability intent for `umf-quality` and downstream validators.

### Baseline provenance

Optional `baseline` records profiler origin metadata:

| Member | Required | Shape & Rules |
| --- | --- | --- |
| `generatedBy` | No | Non-empty string naming the profiler or generator. |
| `profileVersion` | No | Non-empty string naming the profiler/baseline version. |
| `generatedAt` | No | Non-empty timestamp/date string recording generation time. |

### Unknown-content preservation

All object shapes use `additionalProperties: true`. Unrecognized fields and
sibling extensions round-trip losslessly across JSON and YAML.

## Error Semantics

- Missing `expectationType`, `id`, or `kwargs` on an expectation entry MUST fail
  structural validation.
- Invalid `stage` (outside `"raw" | "ingested" | "curated" | "any"`) or invalid
  `severity` (outside `"info" | "warning" | "error" | "critical"`) MUST fail
  structural validation.
- Non-boolean values in `contextualNullability` or empty context keys MUST fail
  structural validation.
- Placing `umf.quality` at `document` scope MUST fail `EXTENSION_SCOPE`
  validation.

## Examples

Module-scope quality suite with baseline metadata:

```json
{
  "expectations": [
    {
      "id": "orders-row-count",
      "expectationType": "expect_table_row_count_to_be_between",
      "kwargs": { "min_value": 1 },
      "stage": "ingested",
      "severity": "error",
      "tags": ["completeness"]
    }
  ],
  "baseline": {
    "generatedBy": "umf-quality-profiler",
    "profileVersion": "0.1.0",
    "generatedAt": "2026-12-08T00:00:00Z"
  }
}
```

Element-scope expectations and generic contextual nullability:

```json
{
  "expectations": [
    {
      "id": "email-format",
      "expectationType": "expect_column_values_to_match_regex",
      "kwargs": { "regex": "^[^@]+@[^@]+\\.[^@]+$" },
      "stage": "curated",
      "severity": "warning"
    }
  ],
  "contextualNullability": {
    "raw_landing": true,
    "curated_export": false
  }
}
```
