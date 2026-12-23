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
    - id: CONTRACT-044
      kind: informed_by
---

# CONTRACT-090: Declared read sets

**Type:** extension schema, library and host boundary. **Version:** proposed
`umf.read-sets` 0.1.0, cursor `umf.read-set-cursor/0.1`, request kind `readSet`
of `umf.access/1`. **Status:** draft, proposed. Nothing is implemented. The
design and its rejected alternatives are in
[SD-037](../solution-designs/SD-037-declared-read-sets.md).

## Purpose

Let a module declare, as reviewed source, a tree of its own declared reads that
a host serves as one call: run as the person, under native row rules, in one
read-only transaction, returning one nested response with a bound cursor on
every collection that has more rows.

## Scope and Boundaries

A read set composes `umf.table-operation/0.1` reads of the same module
([CONTRACT-079](CONTRACT-079-unified-python-access.md), "Declared native table
operation candidate"). It declares no table, column, row rule, predicate or SQL.
Visibility is decided only by the native policy of each table
([CONTRACT-081](CONTRACT-081-table-lifecycle.md), "Typed expressions and row
rules"). Weft owns lowering; `umf_access` owns execution; the host owns
authentication, the session and which read sets it exposes. GraphQL execution
is out of scope; the mapping to GraphQL operation text is in scope.

## Normative Surface

### Source

A module declares `vocabularies["umf.read-sets"].version:"0.1.0"` and stores
`{readSets:ReadSet[]}` at `module.extensions["umf.read-sets"]`. The module must
also declare `umf.tables`. Unknown members and versions are retained, diagnosed
and block interpretation of the read set that contains them.

| Member | Shape | Rules |
| --- | --- | --- |
| ReadSet | `{id,version,parameters,audience,nodes,limits}` | `id` unique in the module, NUL-free, at most 63 UTF-8 bytes; `version` a positive integer; `(id,version)` unique |
| Parameter | `{id,field:Ref}` | As `umf.table-operation/0.1` parameters: exact core Field domain, required, used by at least one bind; at most 64 |
| `audience` | `"person"` | The only value in 0.1.0 |
| Node | `{name,read,bind,fields?,page,more?,children?}` | `name` unique among siblings, matches `^[a-z][a-z0-9_]{0,62}$` |
| `read` | string | ID of a read declaration in this module's `umf.tables.commands`, with `body.kind:"read"` and `replay:"none"`; any `result` except `count` |
| `bind` | `{[parameterId]: Bind}` | Exactly the read's parameters, each once |
| Bind | `{parent:Ref}` or `{input:string}` or `{literal:CoreLiteral}` | `parent` only on a child node, naming a Field the parent node returns; `input` names a read-set parameter. Domains equal, availability compatible, no coercion |
| `fields` | Ref[] | Nonempty, no duplicates, a subset of the read's `fields`. A `page` read's cursor key Fields are returned even when not listed. Omitted means the read's fields |
| `page` | integer | 1 to the read's `maxRows`. For `one` and `optional` reads it is 1 |
| `more` | `"cursor"` or `"omit"` | Default `"cursor"`. Only meaningful for `page` and `many` reads |
| `children` | Node[] | Optional; executed per returned parent row |
| Limits | `{rows,bytes}` | `rows` 1 to 10,000; `bytes` 1 to 8,388,608 |

**Bounds.** Depth (root = 1) at most 4. At most 16 nodes per read set and 256
read sets per module. The static row bound is the sum over nodes of the product
of `page` from the root to that node; it MUST NOT exceed `limits.rows`.

**Admission** refuses, with a pointer-qualified diagnostic and before any
native I/O: an unknown or foreign read; a write, count or batch-audience read; a
missing, extra or mistyped bind; `parent` on a root node or naming a Field the
parent does not return; `fields` outside the read; any bound above. A read set
whose read is itself not admitted is not admitted.

**Versions.** An installation records each `(id,version)` with the digest of its
canonical source. Installing different content under an installed
`(id,version)` refuses with `READ_SET_VERSION_REUSED`.

### Execution

A `readSet` call names `(id,version)`, inputs and optionally
`continue:{path,cursor}`.

1. Inputs are checked as `umf.table-operation/0.1` inputs: exact CoreLiteral,
   required, missing and null distinct. Failure is `INVALID` with the parameter
   path.
2. A first call opens one read-only native lease at `REPEATABLE READ`, with the
   selected session identity, holding the module lifecycle lock and the
   installation-head check once, as CONTRACT-079's declared read profile does for
   one read. Every node runs inside it.
3. Nodes run depth first in declared order. Each runs its declared read with its
   bound values, compiled by the installed trusted Weft compiler from original
   source, as the selected principal. No predicate, field or row limit is added
   beyond `fields` narrowing, the per-parent `page` limit and the parent bind.
4. A child runs only for parent rows returned in this response. An executor MAY
   run one statement per parent or one statement per child node; results MUST be
   identical, in the read's declared order per parent.
5. The executor fetches `page + 1` rows per collection to decide `next`. A
   collection with more rows returns `next` when `more` is `"cursor"` and
   `more:"omitted"` when it is `"omit"`.
6. Uncompressed value octets are measured as rows are added. Crossing
   `limits.bytes`, or a serialized frame above 8,388,608 bytes, refuses the
   whole call with `LIMIT_EXCEEDED` and the response path being added. No
   partial `data` is returned.

A continuation opens a new read-only lease, runs only the node at `path` (and
its children for the rows it returns) from the cursor's key tuple, and labels
the response `consistency:"continuation"`.

### Response

```json
{"schema": "<source digest>", "readSet": "<id>", "version": 1,
 "consistency": "snapshot" | "continuation",
 "etag": "<sha256 hex of canonical data>",
 "data": {"<node>": {"items": [{"<field>": "<value>", "<child>": {"items": []}}],
                     "next": "<cursor>", "more": "omitted"}}}
```

Collections are objects even when empty. `one` and `optional` reads return the
row or `null` instead of a collection. Values use `umf.access/1`'s typed
carriers. Field members use the read's output names; child members use node
names; a node name that equals a returned field name refuses at admission.

### Cursor

`umf.read-set-cursor/0.1` tokens are at most 16,384 characters and use
HMAC-SHA256 under the host's identity-and-session-policy-derived secret
(CONTRACT-079 `SessionPolicy.cursor_secret`). The closed payload binds module,
read-set ID and version, node path, parent key tuple (for a child), input
digest, page size, source, configuration, bundle, head and reference digests,
verified principal and live policy-scope digest, and the complete key tuple of
the last returned row. Any mismatch is `INVALID_CURSOR`. A
`umf.table-cursor/0.1` token is never accepted, and a read-set cursor is never
accepted by a single read.

### GraphQL mapping

`readSetToGraphQL(source,id,version)` returns one named query operation
`<id>_v<version>`: parameters become variables with CONTRACT-044 scalar types;
each `more:"cursor"` collection becomes a connection with `first:<page>`,
`edges{node{...}}` and `pageInfo{endCursor hasNextPage}`; each `more:"omit"`
collection a list field with `first:<page>`; `one`/`optional` a nullable object
field. Output is deterministic to the byte.

`graphQLToReadSet(source,text)` accepts one query operation whose fields are
declared read fields and declared relationships, whose `first` arguments are
literals, and which has no fragments on interfaces or unions, directives,
mutations, subscriptions or conflicting aliases. Anything else refuses with
`GRAPHQL_UNSUPPORTED` and the GraphQL path. It never approximates.

## Conformance

Read sets are implemented once, in the Rust core. Python uses the Python
interface (native Rust binaries); Bun, Node and browsers use the TypeScript
interface (WebAssembly binaries); Go uses a Go interface that calls the native
core through cgo over a C ABI, as a static library, JSON in and JSON out. Every read-set entry point in the core takes and returns canonical
JSON bytes and performs no I/O; execution is a state machine whose statements
the interface runs on its own driver. Interfaces convert values and errors only;
no language layer reimplements read-set logic, and no interface calls another
language. `fixtures/read-sets` (SD-037 section 7)
runs through the core and every interface (SD-037 section 7.1), and each must
produce the canonical expected result. Fixtures contain nothing
language-specific, so a Go runner uses them unchanged. This contract is the authority, not the
implementation: an interface that differs from the core is an interface bug; a case this
contract does not decide is a contract bug, resolved by amending this contract
and adding a fixture before the implementation changes.

## Precedence and Compatibility

Core 0.10.0, `umf.tables` 0.1.0, `umf.table-operation/0.1` and
`umf.table-cursor/0.1` are unchanged. A host or SDK without this contract answers
a `readSet` request with `UNSUPPORTED`. The vocabulary is not selectable until
the fixtures in SD-037 section 7 pass in CI on PostgreSQL 18.

## Error Semantics

Existing `umf.access/1` codes only: `INVALID`, `DENIED`, `LIMIT_EXCEEDED`,
`SCHEMA_MISMATCH`, `INVALID_CURSOR`, `UNSUPPORTED`, `BUSY`. A native denial on
any node fails the whole call with `DENIED` and that node's path; row rules
that hide rows are not denials. Admission codes are `READ_SET_REFERENCE`,
`READ_SET_BIND`, `READ_SET_BOUND`, `READ_SET_VERSION_REUSED` and
`GRAPHQL_UNSUPPORTED`.

## Examples

See SD-037 section 2.2 for a read set and section 2.7 for a call and response.

## Validation Checklist

- [ ] JSON schema `spec/extensions/read-sets/read-sets-0.1.0.schema.json`
- [ ] Fixture schema and the eleven fixtures of SD-037 section 7
- [ ] Rust admission with refusals, exported to Python
- [ ] Rust GraphQL mapping and in-memory executor, exported to Python and to
  WebAssembly with thin TypeScript wrappers, passing the same fixtures in Bun,
  Node and Chromium
- [ ] Differential run across the Python and TypeScript interfaces in CI
- [ ] `umf_access` executor passing every fixture on PostgreSQL 18
- [ ] Weft batched child lowering passing the same fixtures unchanged
- [ ] GraphQL mapping fixture both ways, through every interface
