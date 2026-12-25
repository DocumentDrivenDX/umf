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
**Status:** draft, proposed. The pure functions are implemented in the core and its Rust, Python and WebAssembly
interfaces as the operations `readSets/admit`, `readSets/decode`, `readSets/decodeCursor`, `readSets/encodeCursor`
and `failures/classify`; lowering and the database gate are not. The design, the rejected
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
| `read` | string | A read declaration of this module with `replay:"none"`, a person audience, and any `result` except `count`. It must pass `umf.tables` admission, which for `page` requires `cursorKey` to resolve and the ordering to end with the complete Key |
| `bind` | `{[parameterId]: Bind}` | Exactly the read's parameters, each once |
| Bind | `{parent:Ref}` or `{input:string}` or `{literal:CoreLiteral}` | `parent` only on a child node, naming (by the same Ref, not by output name) a Field the parent returns. Domains are equal and availability compatible, with no coercion. A `literal` must be well formed for its domain |
| `fields` | Ref[] | Nonempty, without duplicates, and a subset of the read's `fields`. Every ordering Field and Key Field of a `page` read is returned even when `fields` leaves it out |
| `page` | integer | 1 to the read's `maxRows`; 1 for `one` and `optional` |
| `more` | `"cursor"` or `"omit"` | Default `"cursor"` on a `page` read. `many` reads have no cursor and need `"omit"`; `one` and `optional` reads take no `more` |
| `maxBytes` | integer | 1 to 8,388,608; default 8,388,608 |

**Bounds.** Depth (the root is 1) is at most 4. A read set has at most 16 nodes,
and a module at most 256 read sets. The static row bound is the sum over nodes of
the product of `page` from the root to that node. It must not exceed 10,000.

**Admission** (`readSets/admit`) refuses, with a `{code,path}` diagnostic whose path is a pointer into the source:

- an unknown or foreign read, or a read the `umf.tables` admission refuses,
  such as an unresolved `cursorKey` (`READ_SET_REFERENCE`, at the node's `read`);
- a write, count or batch read (`READ_SET_REFERENCE`);
- a missing, extra or mistyped bind (`READ_SET_BIND`);
- `parent` on a root, or naming a Field the parent does not return
  (`READ_SET_BIND`);
- `fields` outside the read (`READ_SET_REFERENCE`);
- any bound above (`READ_SET_BOUND`);
- an unknown member, a duplicate read-set ID, a `many` read without `more:"omit"`, or a node named like a returned
  Field of its parent (`READ_SET_SHAPE`).

These codes belong to the `umf.tables` diagnostic set. Admission runs the `umf.tables` admission of the module
once and does not repeat its rules. It returns, per read set, the nodes with their result kinds, returned Fields
and cursor tuple (`after`), the static row bound and `maxBytes`.

### Lowering (Weft)

`lowerReadSet(source, id, inputs, cursor?)` returns one read-only `SELECT` and its
typed parameters. The statement returns exactly one value: the tree as JSON.

- Each node is a `LATERAL` subquery. It runs the node's declared read with its
  bound values, its declared order, and `LIMIT page + 1` (`page` and `many`) or
  `LIMIT 2` (`one` and `optional`, so that a second row is seen), and it is
  correlated to its parent row through `bind.parent`. The order is the read's
  declared `orderBy` unchanged (CONTRACT-079).
- String ordering and cursor comparison use one pinned collation, the same in the `ORDER BY` and in the cursor
  predicate.
- Each collection aggregates with `jsonb_agg` in the read's declared order.
- The statement's one value is `{"<node>": {"rows": [...]}}`, one object per root node, with a `rows` array in
  every collection and node. Each row holds the node's returned Fields and its children's `rows` objects.
  Integers and decimals are JSON strings of their decimal text, floats are CONTRACT-081's sixteen lowercase
  hexadecimal digits of the binary64 value, date, timestamp, uuid, bits128 and binary use their
  `umf.access/1` canonical text, and null is `null`.
- The statement carries the `pg18-read-frame/0.1` guard.
- It adds no predicate, field or limit beyond the read's declaration, `fields`
  narrowing, `page` and the parent correlation.
- With a cursor, it takes the payload that `readSets/decodeCursor` verified, never the token. It lowers only the
  cursor's node and that node's descendants, after the cursor's full ordering tuple and under the cursor's parent
  tuple. The parent is correlated by the same bind, so a parent the person can no longer see gives an empty
  collection.

Inputs are checked before lowering as `umf.table-operation/0.1` inputs; a failure
is `INVALID` with the parameter path.

### Decoding (UMF core)

`readSets/decode` takes `{source, module, readSet, inputs, binding, secret, raw, cursor?, path?}`, where `raw` is
the statement's one value, and `binding` holds the source, configuration, bundle, head and reference digests, the
principal and the policy-scope digest. With `cursor` the raw value is the continuation's `{"rows": [...]}`. It
returns the response or a refusal:

```json
{"schema": "<source digest>", "readSet": "<id>",
 "consistency": "snapshot" | "continuation",
 "data": {"<node>": {"items": [{"<field>": "<value>", "<child>": {"items": []}}],
                     "next": "<cursor>", "more": "omitted"}}}
```

- The decoder drops the extra row of each collection. For that collection it then
  sets `next` (when `more` is `"cursor"`) or `more:"omitted"`. `next` is a token over the last returned row.
- Collections are objects even when empty. `one` and `optional` nodes give the
  row or `null`. For `one`, no row or two rows, and for `optional`, two rows, refuse the whole call with
  `READ_SET_CARDINALITY` at the node's response path. A collection with more rows than it may fetch, a missing or
  extra member and a malformed value are `READ_SET_RESULT` at the raw path.
- A float arrives as hexadecimal binary64 and leaves as `floatToken`, the shortest decimal text that reads back as
  the same value; a decimal-text float, upper-case digits or a non-finite value is refused.
- Crossing `maxBytes` refuses the whole response with `LIMIT_EXCEEDED` and the
  path of the value being added. No partial `data` is returned.
- A result that does not match the read set's shape is refused as a malformed
  result. It is never repaired.

### Cursor (UMF core)

`readSets/encodeCursor` and `readSets/decodeCursor` use HMAC-SHA256 with a secret of at least 32 bytes.
The payload binds:

- the module, read-set ID and node path;
- the tuple of parent Fields named by the child's `parent` binds, for a child, else `null`;
- the input digest and page size;
- the source, configuration, bundle, head and reference digests, principal and policy-scope digest;
- `after`, the last returned row's complete ordering tuple: every `orderBy` Field and then every Key Field not
  already in the ordering, each as its typed carrier.

`readSets/decodeCursor` takes the same call as `readSets/decode` and the token. The core checks the signature, the
contract, module, read set, input digest, page size, binding digests and principal, and that the path names a node
with a cursor, that `parent` holds exactly that node's parent-bind Fields and `after` exactly the node's tuple.
The host holds none of these checks and takes `parent` and `after` only from the verified payload.

Tokens are at most 16,384 characters and are deterministic for one payload and
secret. Any mismatch is `INVALID_CURSOR` at `/cursor`. A single read is a one-node read set
and uses the same token.

### Failures

A native failure of the statement is classified by the shared classifier. Its
names, codes, messages and retryable flag are defined once in [ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md)'s
native-failure table. A read can give `DENIED`, `RETRY` or `NATIVE_FAILURE`; it
cannot give `CONFLICT` or `PRECONDITION_FAILED`, which only writes produce. `failures/classify` classifies all five names and takes `{sqlstate, constraint?, refusals?, table?, tableMap?}`; `refusals` maps a constraint name to `{code, message}` and overrides the code and message of `CONFLICT` and `PRECONDITION_FAILED` (a `23514` without a declared refusal is `NATIVE_FAILURE`). With `DENIED`, it adds
the node path that `tableMap` gives for `table`, and no other reason carries a path. Rows hidden by row rules are not failures.
Request-level codes are the existing `umf.access/1` codes.

## Conformance

`fixtures/read-sets` (SD-037 section 6) uses ADR-010's one fixture format and
runner. The pure checks run through every interface.
Database-case oracles are provisional until the database gate has compared them. The database checks run on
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
- [ ] The sixteen fixtures, with oracle results, in ADR-010's fixture format
- [ ] `admitReadSet`, `decodeReadSetResult` and the cursor codec in the core,
  through every interface
- [ ] Weft `lowerReadSet`, passing the database fixtures
- [ ] PostgreSQL 18 and Lakebase gate runs, kept as CI artifacts
