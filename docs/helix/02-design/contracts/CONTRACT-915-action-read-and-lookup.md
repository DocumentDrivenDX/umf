---
ddx:
  id: CONTRACT-915
  type: contract
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: CONTRACT-900
      kind: references
    - id: CONTRACT-901
      kind: references
    - id: CONTRACT-907
      kind: references
    - id: CONTRACT-911
      kind: references
    - id: CONTRACT-912
      kind: references
  schemas:
    - id: urn:umf:actions:read:1
      version: "1"
      title: Action read and lookup effects schema
      path: spec/extensions/actions/read.schema.json
      schemaFormat: json-schema
---

# CONTRACT-915: Transactional action read and lookup effects

**Profile:** `umf.actions.read/1`. **Requires:** `umf.actions.tx/2`,
`umf.actions.sets/1`. **Status:** proposed.

This contract adds bounded `select` effects, named versioned `read` effects,
and cross-record semi-join `exists` predicates to transactional UMF actions.
It builds on [CONTRACT-911](CONTRACT-911-transactional-action-profile-v2.md)
and [CONTRACT-912](CONTRACT-912-set-selecting-action-effects.md), registering
its effect kinds through
[CONTRACT-907](CONTRACT-907-extension-defined-kinds.md).

## `select` effect

A `select` effect performs a bounded read at its position in recipe order,
observing prior writes in the same transaction without mutating state:

- `id`: unique effect identifier within the action recipe.
- `kind`: `"select"`.
- `record`: target declared Record within the action's admitted read scope.
- `where` (optional): typed predicate from
  [CONTRACT-912](CONTRACT-912-set-selecting-action-effects.md). When `where` is
  present, it MUST satisfy CONTRACT-912 index rules (an index-usable access
  term at the top level or inside a top-level `and`, unless an executor
  advertises a qualified covering-index aggregate capability).
- `fields` (optional): non-empty list of distinct projected field identifiers
  within the admitted read scope.
- `aggregate` (optional): map of output alias identifiers to aggregate
  expressions: `"count"`, `{ "sum": "<field>" }`, `{ "min": "<field>" }`,
  `{ "max": "<field>" }`, `{ "avg": "<field>" }`, or
  `{ "percentile": ["<field>", <p>] }` where `0 <= p <= 1`.
- `group_by` (optional): non-empty list of distinct grouping field identifiers.
- `order_by` (optional): non-empty list of `{ "field": "<id>", "desc"?: bool }`
  sort keys (default `desc: false`).
- `limit`: required integer in `1..=1000` capping returned rows.

A committed outcome MAY return the matched rows for a `select` effect in its
`results` entry (`{ "effect": "<id>", "rows": [...] }`). Read-only actions
composed exclusively of `select`, `read`, and `assert` effects MAY allow
keyless invocation under CONTRACT-911's optional caller-key policy.

## Named versioned `read` declarations and effects

Spaces and conformance fixtures MAY declare reusable, immutable named reads
(`ReadDecl`):

- `name`: read identifier.
- `version`: unsigned 32-bit integer (`>= 1`). A `(name, version)` pair is
  immutable once declared; query changes MUST publish a new version.
- `params` (optional): map of parameter names to declared type names.
- `select`: bounded query specification (`record`, optional `where`, `fields`,
  `aggregate`, `group_by`, `order_by`, and required `limit: 1..=1000`). Inside
  `select.where`, parameter references use `{ "param": "<name>" }`.

An action invokes a declared read with a `read` effect:

- `id`: unique effect identifier within the action recipe.
- `kind`: `"read"`.
- `name`: identifier of a declared `ReadDecl`.
- `version`: unsigned 32-bit integer matching the declared version.
- `params` (optional): map of parameter names to typed value expressions
  (literals or `{ "input": "<id>" }`).

Admission MUST verify that `(name, version)` is declared, all declared
parameters are supplied with compatible types, the target record and projected
fields fit the action's read scope, and the underlying `select.where` obeys
CONTRACT-912 index rules. Execution semantics match executing the bound
`select` at the `read` effect's recipe position.

## Cross-record semi-join `exists` predicate

This profile specifies the cross-record semi-join predicate usable in both
`umf.actions.sets/1` (`set`, `delete`, `assert`) and `umf.actions.read/1`
(`select`, `ReadDecl`) predicates, including under `not`:

```json
{
  "exists": {
    "in": "<record_id>",
    "match": {
      "<target_field>": "<valueExpr> | { \"field\": \"<outer_field_id>\" }"
    },
    "where": "<optional inner predicate>"
  }
}
```

- `exists` evaluates to `true` if and only if at least one live row in record
  `in` satisfies every equality in `match` and, when present, the inner
  `where` predicate evaluated against the inner row.
- Each value in `match` is either a typed `valueExpr` (literal,
  `{ "input": "<id>" }`, or `{ "param": "<id>" }`) or an outer-row field
  reference `{ "field": "<outer_field_id>" }`.
- **Index and scope rule:** at least one matched target field in `match` MUST
  be a declared key or indexed field on record `in`, and the action MUST hold
  admitted read scope for record `in` and every referenced field.
- `exists` tests existence only (semi-join); it never projects columns from
  record `in` or multiplies outer rows.

## Shared conformance

The [read-and-exists](../../../../fixtures/actions-tx/read-and-exists.json)
conformance fixture verifies `exists` semi-join guards (including `not` and
`is_null`), `expect.on_unmet: "report"`, bounded `select` with effect-time
visibility, and named versioned `read` execution. Schema definitions live in
[read.schema.json](../../../../spec/extensions/actions/read.schema.json).
