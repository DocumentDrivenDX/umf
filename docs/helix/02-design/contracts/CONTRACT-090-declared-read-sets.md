---
ddx:
  id: CONTRACT-090
  type: contract
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: SD-037
      kind: informed_by
    - id: CONTRACT-079
      kind: informed_by
    - id: CONTRACT-081
      kind: informed_by
---

# CONTRACT-090: Declared read sets

**Type:** extension schema and pure functions. **Version:** proposed
`umf.read-sets` 0.1.0, and request kind `readSet` of `umf.access/1`.
**Status:** draft, proposed. Nothing is implemented. The design, the rejected
alternatives and the acceptance gate are in
[SD-037](../solution-designs/SD-037-declared-read-sets.md).

## Purpose

A module declares, as reviewed source, a tree of its own declared reads. UMF and
Weft turn the tree into one statement and turn that statement's result into one
nested, per-person response with bound cursors.

## Scope and Boundaries

A read set composes `umf.table-operation/0.1` reads of the same module
([CONTRACT-079](CONTRACT-079-unified-python-access.md)). It declares no table,
column, row rule, predicate or SQL. Visibility is decided only by each table's
native policy ([CONTRACT-081](CONTRACT-081-table-lifecycle.md)).

UMF supplies pure functions only: admission, response decoding, the cursor codec,
and failure classification through the shared classifier. Weft supplies the
lowering to one statement. The host owns authentication, the connection,
the transaction, executing the statement, and which read sets it exposes. The
interfaces, the C ABI, the fixture format and the classifier are those of
[ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md). GraphQL is
out of scope.

## Normative Surface

### Source

A module declares `vocabularies["umf.read-sets"].version:"0.1.0"` and stores
`{readSets:ReadSet[]}` at `module.extensions["umf.read-sets"]`. The module must
also declare `umf.tables`. Unknown members and versions are retained and
diagnosed, and they block interpretation of the read set that contains them.

| Member | Shape | Rules |
| --- | --- | --- |
| ReadSet | `{id,parameters,nodes,maxBytes?}` | `id` is unique in the module, NUL-free, and at most 63 UTF-8 bytes |
| Parameter | `{id,field:Ref}` | As `umf.table-operation/0.1` parameters; used by at least one bind; at most 64 |
| Node | `{name,read,bind,fields?,page,more?,children?}` | `name` is unique among siblings, matches `^[a-z][a-z0-9_]{0,62}$`, and is not one of the node's field output names |
| `read` | string | A read declaration of this module with `replay:"none"`, a person audience, and any `result` except `count` |
| `bind` | `{[parameterId]: Bind}` | Exactly the read's parameters, each once |
| Bind | `{parent:Ref}` or `{input:string}` or `{literal:CoreLiteral}` | `parent` only on a child node, naming a Field the parent returns. Domains are equal and availability compatible, with no coercion |
| `fields` | Ref[] | Nonempty, without duplicates, and a subset of the read's `fields`. A `page` read's key Fields are always returned |
| `page` | integer | 1 to the read's `maxRows`; 1 for `one` and `optional` |
| `more` | `"cursor"` or `"omit"` | Default `"cursor"` |
| `maxBytes` | integer | 1 to 8,388,608; default 8,388,608 |

**Bounds.** Depth (the root is 1) is at most 4. A read set has at most 16 nodes,
and a module at most 256 read sets. The static row bound is the sum over nodes of
the product of `page` from the root to that node. It must not exceed 10,000.

**Admission** refuses, with a pointer-qualified diagnostic:

- an unknown or foreign read (`READ_SET_REFERENCE`);
- a write, count or batch read (`READ_SET_REFERENCE`);
- a missing, extra or mistyped bind (`READ_SET_BIND`);
- `parent` on a root, or naming a Field the parent does not return
  (`READ_SET_BIND`);
- `fields` outside the read (`READ_SET_REFERENCE`);
- any bound above (`READ_SET_BOUND`).

These codes belong to the `umf.tables` diagnostic set.

### Lowering (Weft)

`lowerReadSet(source, id, inputs, cursor?)` returns one read-only `SELECT` and its
typed parameters. The statement returns exactly one value: the tree as JSON.

- Each node is a `LATERAL` subquery. It runs the node's declared read with its
  bound values, its declared order, and `LIMIT page + 1`, and it is correlated to
  its parent row through `bind.parent`.
- Each collection aggregates with `jsonb_agg` in the read's declared order.
- Each value is rendered in its `umf.access/1` canonical text carrier. Float8
  uses CONTRACT-081's hexadecimal binary64.
- The statement carries the `pg18-read-frame/0.1` guard.
- It adds no predicate, field or limit beyond the read's declaration, `fields`
  narrowing, `page` and the parent correlation.
- With a cursor, it lowers only the cursor's node and that node's descendants,
  from the cursor's key tuple, under the cursor's parent key.

Inputs are checked before lowering as `umf.table-operation/0.1` inputs; a failure
is `INVALID` with the parameter path.

### Decoding (UMF core)

`decodeReadSetResult(source, id, inputs, result, cursorSecret, consistency)`
takes the statement's one value as bytes and returns the response or a refusal:

```json
{"schema": "<source digest>", "readSet": "<id>",
 "consistency": "snapshot" | "continuation",
 "data": {"<node>": {"items": [{"<field>": "<value>", "<child>": {"items": []}}],
                     "next": "<cursor>", "more": "omitted"}}}
```

- The decoder drops the extra row of each collection. For that collection it then
  sets `next` (when `more` is `"cursor"`) or `more:"omitted"`.
- Collections are objects even when empty. `one` and `optional` nodes give the
  row or `null`; for `one`, a missing row or more than one row is the same
  cardinality refusal a single `one` read gives (CONTRACT-079), with the path.
- Crossing `maxBytes` refuses the whole response with `LIMIT_EXCEEDED` and the
  path of the value being added. No partial `data` is returned.
- A result that does not match the read set's shape is refused as a malformed
  result. It is never repaired.

### Cursor (UMF core)

`encodeCursor(payload, secret)` and `decodeCursor(token, secret)` use HMAC-SHA256.
The payload binds:

- the module, read-set ID and node path;
- the parent key tuple, for a child;
- the input digest and page size;
- the source digest, principal and policy-scope digest;
- the complete key tuple of the last returned row.

Tokens are at most 16,384 characters and are deterministic for one payload and
secret. Any mismatch is `INVALID_CURSOR`. A single read is a one-node read set
and uses the same token.

### Failures

A native failure of the statement is classified by the shared classifier, whose
names (`CONFLICT`, `RETRY`, `NATIVE_FAILURE`) and retryable flag are defined once in
[ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md). A read can give `RETRY` (for example a serialization failure on a replica) or
`NATIVE_FAILURE`; it cannot give `CONFLICT`. When the native failure is a permission
denial, the decoder also names the first node whose table the error names, using
the lowering's table map, and the request reports `DENIED`. Rows hidden by row
rules are not failures.
Request-level codes are the existing `umf.access/1` codes.

## Conformance

`fixtures/read-sets` (SD-037 section 6) uses ADR-010's one fixture format and
runner. The pure checks run through every interface. The database checks run on
PostgreSQL 18 and on Lakebase, run by batten workers with the one database gate
harness, and gate selectability and promotion of this contract (SD-037 section 8).
The Lakebase result is a recorded run attached to the PR.

## Precedence and Compatibility

Core 0.10.0, `umf.tables` 0.1.0 and `umf.table-operation/0.1` are unchanged. A
host or SDK without this contract answers a `readSet` request with `UNSUPPORTED`.
The vocabulary is not selectable until the gate passes. The statement order for
the host's lifecycle check is added here from `migration-during-call.json`.

## Validation Checklist

- [ ] JSON schema `spec/extensions/read-sets/read-sets-0.1.0.schema.json`
- [ ] The fifteen fixtures, with oracle results, in ADR-010's fixture format
- [ ] `admitReadSet`, `decodeReadSetResult` and the cursor codec in the core,
  through every interface
- [ ] Weft `lowerReadSet`, passing the database fixtures
- [ ] PostgreSQL 18 and Lakebase gate runs, kept as CI artifacts
