---
ddx:
  id: SD-037
  type: solution-design
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: CONTRACT-079
      kind: informed_by
    - id: CONTRACT-081
      kind: informed_by
    - id: CONTRACT-044
      kind: informed_by
    - id: CONTRACT-087
      kind: informed_by
---

# SD-037: Declared read sets, one per-person snapshot built by the host

**Status:** proposed, design only. Nothing here is implemented. The exact rules
are proposed in [CONTRACT-090](../contracts/CONTRACT-090-declared-read-sets.md).
The questions in section 11 wait for the owner.

## 1. The problem

An application authored as a UMF document has pages. A page needs, in one
request, everything the signed-in person may see for that screen: for example,
the person's teams with their members, and the person's apps with each app's
latest version. UMF can serve each of those reads. It cannot serve the page.

### 1.1 What a page can call today

| Surface | What it gives a page | Why it is not enough |
| --- | --- | --- |
| `umf.table-operation/0.1` read ([CONTRACT-079](../contracts/CONTRACT-079-unified-python-access.md), "Declared native table operation candidate") | One table, a declared field list, `where`, `orderBy`, a `page` result with a keyset cursor, `maxRows` 1 to 1000. Runs as the person under native row rules | One table per call, no nesting. A page with children issues one read per parent row |
| `weft.pg-select/0.1` fixed query ([CONTRACT-081](../contracts/CONTRACT-081-table-lifecycle.md), "Fixed typed PostgreSQL query source") | Joins, aggregates, CTEs in reviewed SQL, as the person | Flat rows only, "no caller-selected pagination", at most 1000 rows. The author writes SQL; a declaratively authored application has no SQL author |
| GraphQL ([CONTRACT-009](../contracts/CONTRACT-009-graphql-sdl.md), [CONTRACT-044](../contracts/CONTRACT-044-ddd-graphql.md)) | UMF projects schemas to and from SDL | UMF has no GraphQL executor. A host that serves GraphQL generates its own. The managed application host has no GraphQL in its locked module set |
| The access transport `umf.access/1` (CONTRACT-079, "Transport boundary") | `read` and `apply` | `read` is one record with filters, order and an optional relationship step |

### 1.2 Evidence from a consumer

A consumer host ran an app studio's records (teams, team members, apps, app
versions) as four UMF tables with person row rules, with no Node process, on a
local PostgreSQL 18 and on a managed application host backed by a managed
PostgreSQL service (consumer commit
`9147b4a3`, file `examples/studio-records/studio_records/operations.py`).

- **The page cannot call table reads directly on the managed host.** That host
  exposes only the application's operations to a page. So the page's view had to
  become a hand-written Python operation, `studio_page`.
- **`studio_page` issues 2 + T + A reads for T teams and A apps:** one read of
  teams, one of apps, then one read of members for each team and one read of the
  latest version for each app. Each read is a separate native lease. By
  CONTRACT-081's statement budget ("Ordinary read, page or count: 8") that is
  8 × (2 + T + A) statements: for 10 teams and 40 apps, 52 reads and 416
  statements, in 52 transactions.
- **The reads do not see one state.** Each read has `consistency:"statement"`.
  A version saved between the apps read and a latest-version read appears for
  one app and not for another in the same page.
- **Cursors are followed in a loop with no total bound.** The helper reads until
  the cursor is empty. The page has no way to ask for "the first 50 apps and a
  cursor for the rest"; the operation either loads everything or is changed by
  hand.
- **Reads return more than the page uses.** The latest-version read returns the
  whole version row, including the stored document (capped by that example at
  256 KiB), to obtain one number. For 40 apps that is up to 10 MiB read to show
  40 integers.
- **Every page of every application needs this code.** The app studio's apps
  are declarative UMF documents. A hand-written Python operation per page is
  application code that the authoring tool cannot produce, review or preview.
- **Before the Node-free path,** the same page read one "worker snapshot": the
  host loaded up to 1,000 rows of every table and a JavaScript worker decided
  what the person sees. That evaluator is the app studio's own JavaScript, and
  the consumer's backend no longer runs Node or any JavaScript engine. Its job,
  deciding visibility, is now done by UMF's row rules in PostgreSQL; what is
  missing is the shape.

### 1.3 What a fix must keep

- Row rules stay in PostgreSQL. The host never decides who sees a row.
- Paging stays keyset paging with bound cursors (CONTRACT-079 `umf.table-cursor/0.1`).
- No SQL from a page or from runtime input. Every statement comes from Weft
  compiling reviewed source.
- No silent truncation. A response is complete, or it says where it stops and
  how to continue, or it refuses.
- No new process or interpreter on the host: the host is a Python process
  importing `umf-core`, `umf-access` and `umf-weft`.
- One Rust implementation with bindings: the Python wheel the host imports,
  and a thin TypeScript package over WebAssembly for browsers and other
  TypeScript consumers. The same fixtures run through every binding, and the
  contract, not the implementation, decides what is correct (section 7).

## 2. The proposal

A module declares **read sets**. A read set is a named, versioned tree of
existing declared reads. The host serves each read set as one call. The call
runs every read in the tree as the person, in one read-only transaction, and
returns one nested document with a cursor on every collection that has more
rows.

### 2.1 Where it lives

A new module-scope vocabulary, `umf.read-sets` 0.1.0, at
`module.extensions["umf.read-sets"]`, beside `umf.tables`. It references the
same module's `umf.table-operation/0.1` reads by ID. It declares no table, rule
or SQL of its own. `umf.tables` 0.1.0 is unchanged.

### 2.2 The shape

```json
{
  "readSets": [
    {
      "id": "studio_page",
      "version": 1,
      "parameters": [],
      "audience": "person",
      "nodes": [
        {
          "name": "teams",
          "read": "list_teams",
          "fields": ["team_id", "team_name"],
          "page": 50,
          "children": [
            {
              "name": "members",
              "read": "list_members",
              "bind": {"tm_team": {"parent": "team_id"}},
              "fields": ["tm_principal", "tm_role"],
              "page": 50
            }
          ]
        },
        {
          "name": "apps",
          "read": "list_apps",
          "fields": ["app_id", "app_name", "app_team", "app_owner"],
          "page": 50,
          "children": [
            {
              "name": "latest",
              "read": "list_versions",
              "bind": {"ver_app": {"parent": "app_id"}},
              "fields": ["ver_number"],
              "page": 1,
              "more": "omit"
            }
          ]
        }
      ],
      "limits": {"rows": 3000, "bytes": 4194304}
    }
  ]
}
```

Field names are shown short here; the source uses exact core `Ref`s.

| Member | Meaning |
| --- | --- |
| `id`, `version` | Stable identity. A changed tree is a new `version`. The page names both |
| `parameters` | Typed inputs of the read set, as `umf.table-operation/0.1` parameters: exact core Field domains, every one required and used |
| `audience` | `person` only in 0.1. A batch read set is not served to pages and is out of scope |
| `nodes[].read` | A declared read of the same module with `result:"page"` or `result:"many"`, or `one`/`optional` |
| `nodes[].bind` | Values for that read's parameters: `{"parent": field}` (a field of the parent row), `{"input": parameter}` (a read-set parameter) or a literal. Every read parameter is bound exactly once; domains must be equal, with no coercion |
| `nodes[].fields` | A subset of the read's declared fields. Key fields of a paged read are always returned, so cursors work. Omitted means all |
| `nodes[].page` | Rows returned for this collection per parent, 1 to the read's `maxRows` |
| `nodes[].more` | `cursor` (default): return a continuation cursor when more rows exist. `omit`: return no cursor; used for "first N" children such as the latest version. `omit` is visible in the response as `more:"omitted"`, never as silence |
| `nodes[].children` | Nested nodes, executed once per returned parent row |
| `limits` | Declared ceilings for this read set, at most the profile's ceilings (section 2.6) |

### 2.3 How it runs

1. The host authenticates the person and selects their identity exactly as for
   a single read (CONTRACT-079 `SessionIdentity`, or CONTRACT-087's signed
   identity when that profile is selected).
2. One read-only native lease, `REPEATABLE READ`, holds the shared module lock
   and the installation-head check once for the whole tree.
3. Each node's read runs in tree order: depth first, in declared order. The read
   is the declared read, compiled by Weft from reviewed source, with
   the bound values. Native RLS applies to every statement.
4. Children run for the parent rows actually returned. Weft may lower all
   children of one node into one statement (`parent key = ANY($1)` with a per-parent
   row limit), or the executor may run one statement per parent row inside the
   same transaction. Both are allowed; the result must be identical. The fixtures
   in section 7 decide it, not the strategy.
5. The response is built, measured against `limits.bytes` and the 8 MiB frame
   bound, and returned whole, or refused whole.

With batched children, the example above is 4 business statements plus the
lease's fixed statements, in one transaction, whatever T and A are.

### 2.4 Row rules

- The read set adds no visibility. Each node is an ordinary declared read, and
  each statement is filtered by its own table's SELECT policy for this person.
- A child row is not visible because its parent is. A team the person sees may
  have member rows the person does not see; those are absent, exactly as when
  the person calls `list_members` alone. (The consumer's model is in this case
  today: a person sees only their own member row.)
- A parent row the person cannot see produces no children, because children run
  only for returned rows. Binding a child to a parent field never reaches a row
  through a hidden parent.
- A read set cannot name a read of another module or a batch read. Admission
  refuses it.
- Nothing the host or page supplies can widen a read: inputs bind declared
  parameters only, and `fields` only narrows.

### 2.5 Cursors and paging

- Each collection that stopped early returns `next`, an opaque
  `umf.read-set-cursor/0.1` token. Its payload binds the module, read set ID
  and version, the node path, the parent row's key (for a child), the read
  set's input digest, the requested page size, the source, configuration,
  bundle, head and reference digests, the verified principal and the live
  policy-scope digest: the same facts `umf.table-cursor/0.1` binds, plus the
  path and parent key. It uses the same HMAC-SHA256 with the host's
  identity-derived secret.
- A continuation is a call with `{readSet, version, inputs, continue:{path,
  cursor}}`. It returns the next page of that one collection, with first pages
  of its children. Other collections are not re-read.
- A continuation runs in a new transaction. It is live keyset paging, as
  CONTRACT-081 states for single reads: it is not the first call's snapshot, and
  the response says so (`consistency:"continuation"`).
- A cursor minted for one person, read set version, source or policy scope is
  refused for any other (`INVALID_CURSOR`).

### 2.6 Size limits

Rows are bounded when the read set is admitted, not when it runs:

- Static row bound: the sum, over every node, of the product of `page` along
  its path. For the example: 50 + 50 × 50 + 50 + 50 × 1 = 2,650. Admission
  refuses a read set whose static bound exceeds `limits.rows`, and
  `limits.rows` may not exceed 10,000.
- Depth at most 4 (the same as a `via` path), at most 16 nodes, at most 64
  parameters.
- Bytes are measured at run time: uncompressed value octets against
  `limits.bytes` (default 4 MiB, at most 8 MiB), and the serialized frame
  against 8 MiB, as for single reads. Excess refuses the whole response with
  `LIMIT_EXCEEDED` and the path of the node being added. No partial response.

So a page never receives a silently clipped tree. Too many rows cannot happen;
too many bytes is a refusal that names where.

### 2.7 How a page says what it needs

A page names a read set by `id` and `version` and passes inputs. That is all.
The page does not send fields, filters or depth: those are in the reviewed
document. An authoring tool that lets an author drag a list of apps onto a page
writes, or extends, a read set in the module; the reviewer sees the read set in
the same diff as the page. Narrower views use another read set, not a runtime
argument.

On the wire this is a third request kind of `umf.access/1`:

```json
{"contract": "umf.access/1", "schema": "<source digest>", "kind": "readSet",
 "readSet": "studio_page", "version": 1, "inputs": {}}
```

Response:

```json
{"schema": "<source digest>", "readSet": "studio_page", "version": 1,
 "consistency": "snapshot",
 "data": {
   "teams": {"items": [
     {"team_id": "t-1", "team_name": "Platform",
      "members": {"items": [{"tm_principal": "p1", "tm_role": "admin"}]}}
   ]},
   "apps": {"items": [
     {"app_id": "a-1", "app_name": "Timesheets", "app_team": "t-1", "app_owner": "p1",
      "latest": {"items": [{"ver_number": "000003"}], "more": "omitted"}}
   ], "next": "<umf.read-set-cursor/0.1>"}
 }}
```

Values use the transport's existing typed carriers (`integerToken`,
`decimalToken`, `uuid` and so on).

A host serves each declared read set as an operation a page can call, without
application code. The host still decides which read sets a page may call at
all (its operation catalog); it cannot change what a read set returns.

### 2.8 Caching and versioning

- **No shared cache.** Two people get different answers from the same read set.
  The host sends `Cache-Control: private, no-store`.
- **A validator, not a cache.** The response carries `etag`, the SHA-256 of
  its canonical bytes. A page that already holds that tag can skip re-rendering.
  The host still runs the reads; PostgreSQL offers no cheap "nothing you can see
  changed" signal, and inventing one would mean tracking visibility outside the
  row rules.
- **Versioning.** A read set's `version` is authored. Changing its tree, fields,
  pages or limits without a new version is an admission error against the
  previously installed source (the installation keeps the prior digest). A page
  that asks for a version the installation does not have gets
  `SCHEMA_MISMATCH`, as for any source drift. Old and new versions can be
  installed together during a release.

### 2.9 GraphQL

A read set is a persisted GraphQL query with a fixed selection. UMF defines the
mapping and owns no GraphQL executor.

| Read set | GraphQL |
| --- | --- |
| Read set `id`, `version` | Named operation `query studio_page_v1` |
| `parameters` | Operation variables, typed by CONTRACT-044's scalar mapping |
| Root node | A root field named by the node, with `first: <page>` |
| Child node with `bind.parent` over a declared relationship | An object field on the parent type, with `first: <page>` |
| `fields` | The leaf selection |
| Collection with cursor | A connection: `edges { node }`, `pageInfo { endCursor hasNextPage }` |
| `more:"omit"` | A list field with `first`, no `pageInfo` |

Two functions, both pure and deterministic:

- `readSetToGraphQL(source, id, version)` returns the operation text. A host
  that serves GraphQL (a local host, say) registers it as a persisted query, so
  a page gets the same tree either way.
- `graphQLToReadSet(source, operationText)` admits a persisted operation as a
  read set only if every field is a declared read field or a declared
  relationship, every `first` is a literal, and there are no fragments with
  type conditions, directives, unions, aliases of one field to two shapes, or
  mutations. Anything else is refused with the GraphQL path, never approximated.

On the managed host, where GraphQL is not served, a page calls the read set.
Where GraphQL is served, the page may send the persisted operation. Neither host
accepts an ad hoc selection.

## 3. Alternatives rejected

| Alternative | Why not |
| --- | --- |
| A hand-written operation per page, as now | 2 + T + A reads in as many transactions; no single state; no bound; application code the authoring tool cannot write or review. It is the status quo the problem section measures |
| Let a page call table reads directly | The managed host does not expose table commands to pages. Even where allowed, the browser does the N + 1 round trips and gets no single state |
| Serve GraphQL on every host | The managed host's locked module set has no GraphQL executor, and arbitrary selections need runtime cost limits instead of admission-time bounds. Persisted queries are read sets; section 2.9 gives the mapping without the executor |
| One `weft.pg-select/0.1` query per page | Flat rows, no paging, at most 1000 rows, parent columns repeated on every child row. It needs SQL from an author a declarative tool does not have |
| Restore the worker's model: load all rows, filter in the host | Visibility would be decided outside the row rules, by a second evaluator that must agree with them forever. It reads every row to show a few |
| A fifth member of the `umf.tables` 0.1.0 payload | That payload has four required members and unknown members block interpretation. Adding one changes a draft contract under existing inspectors. A separate vocabulary versions on its own |
| A per-person snapshot table kept current by triggers | Write amplification on every change, storage per person, staleness when rules or memberships change, and triggers outside the declared surface |
| Put the read set in the app studio's `umf.ux` vocabulary | Then its meaning is whatever that studio's code does: no UMF contract, no shared fixtures, and a Python-only backend cannot run that code. Reads and row rules are UMF's; the tree of reads belongs beside them, specified once and implemented once in Rust |

## 4. Compatibility and versioning

- **Core 0.10.0, `umf.tables` 0.1.0, `umf.table-operation/0.1`:** unchanged. A
  document with no `umf.read-sets` behaves exactly as today.
- **`umf.read-sets` 0.1.0:** a new registered module-scope vocabulary. Unknown
  versions and unknown members are preserved and block interpretation, as for
  every UMF extension.
- **`umf.access/1`:** gains request kind `readSet`. A host or SDK that does not
  know it answers `UNSUPPORTED`, which is an existing known code; clients
  already fail closed on it. No existing request or response changes.
- **Cursors:** `umf.read-set-cursor/0.1` is a new token type. `umf.table-cursor/0.1`
  is unchanged, and neither is accepted in place of the other.
- **Releases:** the vocabulary ships as proposed and is not selectable until
  its slices (section 8) pass their fixtures in CI, as SD-034 does for its
  profile. A release that adds it is a 0.10.x release with an entry in
  `CHANGELOG.md` under the release that ships code. This design-only change adds
  no changelog entry.
- **TypeScript:** the TypeScript package gains read-set admission, the GraphQL
  mapping and typed decoding of `readSet` responses as thin wrappers over the
  Rust core compiled to WebAssembly, in the same `*-rust-default.ts` form as its
  table and GraphQL modules today. It does not execute read sets against a
  database; hosts do that from Python.
- **Generated clients:** `umf_codegen` gains a typed method per read set
  returning nested generated DTOs. Until that slice, a selected read set blocks
  generation with an explicit refusal, never a silent skip.

## 5. What the host does and does not do

UMF owns the declaration, its admission, the compiled reads, the executor
(`umf_access`), the cursor and the GraphQL mapping. The host:

- authenticates the person and supplies the session, as for every read;
- lists which read sets a page may call;
- maps a stored principal to a display name if it wants to (the consumer's
  `studio_page` turns native roles into person names; that is presentation, not
  part of a read set);
- adds host facts such as "who am I" beside the response, not inside `data`.

## 6. Migration of the consumer's `studio_page`

Today: `studio_page` in `examples/studio-records/studio_records/operations.py`
(about 55 lines plus a 30-line read helper) issues 2 + T + A reads, follows
cursors without a bound, returns each latest version's whole row, and is
registered as an application operation.

After:

1. Add the read set of section 2.2 to the module, beside the four tables and
   their commands. No new read is needed: `list_teams`, `list_members`,
   `list_apps` and `list_versions` (already ordered by version, descending)
   are used as they are.
2. Delete `studio_page` and its entry in `DECLARED`. The host serves
   `studio_page` version 1 from the declaration.
3. The page reads `data.teams.items[]` and `data.apps.items[]`, follows
   `next` when the person scrolls past 50, and shows `latest.items[0].ver_number`.
4. Three things the Python did move out of the read:
   - `me`: the host adds the signed-in subject beside the response;
   - role to person name: host presentation (section 5);
   - `int(ver_number)`: the page converts, until derived values exist in the
     app vocabulary. The read set returns the stored text.
5. The consumer's hosted test keeps its two-person case: the second person's
   `studio_page` call returns empty `teams` and `apps`, now from the read set.

Result for 10 teams and 40 apps: one transaction, 4 business statements with
batched children (52 with the per-parent fallback, still in one transaction),
under 2 KiB of version data instead of up to 10 MiB, and no Python.

## 7. Conformance fixtures

A new directory `fixtures/read-sets/`, each file validated by
`spec/extensions/read-sets/fixture-read-set.schema.json`, in the same style as
`fixtures/actions-tx`: records with keys and fields, row rules per person,
initial state, read sets, then steps of calls with expected responses. Each
adapter maps them to its own forms.

Each fixture states row rules as UMF `RowRule`s and also the rows each person
sees per table (`visible`). Row-rule semantics belong to CONTRACT-081 and are
not re-proved here: the PostgreSQL adapter installs the real rules and first
checks that `visible` matches what PostgreSQL returns for each person; the
in-memory adapters use `visible` directly. So an in-memory implementation does
not need a row-rule evaluator to run these fixtures.

| Fixture | What it proves | Example case |
| --- | --- | --- |
| `studio-page.json` | The section 2.2 tree for two people over the same rows | Person `p1` admins team `t-1` with apps `a-1`, `a-2`; `p2` owns `t-2`. `p1`'s call returns `teams:[t-1]` with `members:[p1]`, `apps:[a-1,a-2]` with `latest` numbers 3 and 1. `p2`'s call returns only `t-2`. Neither response contains the other's rows or cursors |
| `child-row-rules.json` | A visible parent does not make its children visible | `p1` sees team `t-1`; `t-1` has members `p1`, `p3`; member select rule is "names me". `members` is `[p1]` and has no `next` |
| `hidden-parent.json` | Children run only for returned parents | App `a-9` in a team `p1` cannot see; versions of `a-9` exist. `p1`'s response has no `a-9` and the executor issues no child read bound to `a-9` (checked through the adapter's statement log) |
| `paging-and-cursors.json` | Pages, continuation, cursor binding | 120 apps visible to `p1`, page 50: first call returns 50 and `next`; continuing returns 50 and `next`; the third returns 20 and no `next`. The second page's cursor sent by `p2` gives `INVALID_CURSOR`; sent after the source digest changes gives `INVALID_CURSOR`; a child cursor for team `t-1`'s members continues only `t-1` |
| `more-omitted.json` | `more:"omit"` is visible | App with 7 versions, `latest` page 1: one item and `more:"omitted"`, no cursor |
| `single-state.json` | One snapshot for the first call | Step 1 starts the call; after `teams` is read the adapter commits a new version of `a-1` in another session; `latest` for `a-1` is still the old number. A second call sees the new one. A continuation after the commit is labelled `continuation` |
| `inputs.json` | Parameters, binding, missing and null | Read set `app_versions(app)` over `list_versions`: missing `app` gives `INVALID` with the parameter path; `null` for a required text gives `INVALID`; `a-1` returns its versions |
| `admission.json` | Static refusals, no execution | Depth 5; 17 nodes; static row bound 10,050; a `bind` with a text parent field to an integer parameter; a read of another module; a batch read; `fields` naming a field the read does not declare; a child bound to no parent field. Each refuses with its source path and code |
| `byte-limit.json` | Whole-response refusal | `limits.bytes` 2048 and rows whose values total 3000 octets: `LIMIT_EXCEEDED` with path `/apps/items/2`, no `data` |
| `versions.json` | Version drift | Installation has `studio_page` v1 and v2; a call for v3 gives `SCHEMA_MISMATCH`; v1 and v2 both answer |
| `graphql-mapping.json` | Section 2.9 both ways | `studio_page` v1 maps to a fixed operation text, byte for byte; that text maps back to the same read set; an operation with an inline fragment on an interface, a directive, or a non-literal `first` is refused with its GraphQL path |

The first slice proves correctness with the per-parent strategy. The batched
strategy must then pass the same files with no change to them.

### 7.1 Which binding runs which fixture

Read sets are implemented once, in Rust. The fixtures run through every way
that implementation is reached, to prove the contract and to prove each binding
is faithful (codecs, carriers, error codes and paths, canonical bytes).

| Fixture | Rust, `cargo test` | Python wheel (`umf-core`, `umf_access`) | TypeScript over WebAssembly (Bun and Chromium) |
| --- | --- | --- | --- |
| `admission.json`, `graphql-mapping.json` | Yes | Yes | Yes |
| `versions.json` | Admission part | Yes, on PostgreSQL 18 | Admission part |
| `studio-page.json`, `child-row-rules.json`, `more-omitted.json`, `inputs.json`, `byte-limit.json`, `paging-and-cursors.json` | Yes, in-memory executor | Yes, `umf_access` on PostgreSQL 18, and the in-memory executor | Yes, in-memory executor |
| `hidden-parent.json` | Yes, by its read log | Yes, by the statement log | Yes, by its read log |
| `single-state.json` | No: needs concurrent sessions | Yes, on PostgreSQL 18 | No |

The in-memory executor is Rust in the crate, not only under `#[cfg(test)]`, so
both bindings can call it. It checks the contract's execution rules without a
database and lets an authoring tool preview a page over sample rows. No host
uses it to serve people; hosts run `umf_access` against PostgreSQL.

Every binding also decodes every expected response with its own typed decoder
and re-encodes it canonically; the bytes must match the fixture. Cursor tokens
are host-secret HMACs, so fixtures compare a cursor only within one run
(continue with it, refuse it for another person), never across runs, as
`fixtures/actions-tx` does for emit ids.

### 7.2 What already runs through more than one binding today

Read in this repository at `origin/main` `460c8dbf`; not run for this design.

| Corpus | Rust or Python | TypeScript |
| --- | --- | --- |
| `fixtures/actions/*.json` and `fixtures/actions/cases.json` | `python/tests/test_action_rule_native.py` runs `approve.json` through the Rust rule evaluator in the wheel | `tests/actions/case-corpus.ts` runs the cases with identical assertions in Bun and Chromium through the TypeScript package, whose action authoring and selectors are Rust (`createActionAuthoringRustDefault`, `createActionSelectorsRustDefault` in `src/index-node-v4.ts`). This is the pattern section 7.1 follows |
| `fixtures/actions-tx/*.json` | The Rust simulator in `crates/umf-codegen/src/actions/tx_v2.rs` (test only); Python checks the files against their schema | None |
| `fixtures/actions-binding/vectors.json` | `python/tests/test_action_fixture_vectors.py` | None |
| `fixtures/signed-identity/vectors-0.1.json` | `python/umf_access/tests/test_signed_identity*.py` | None |

In Bun, `src/index-node-v4.ts` loads the Rust core as a native Node addon
(`bindings/core/node`); in Chromium it is WebAssembly. Both are bindings of the
same Rust.

### 7.3 The contract is the authority

The implementation is not the reference; CONTRACT-090 is. Two kinds of
disagreement are handled differently:

- **A binding differs from Rust** on a fixture (a value, a code, a path, a
  byte): a binding bug. Fix the binding.
- **The contract does not decide a case** that a fixture, a review or a
  differential run exposes: a contract bug. Amend CONTRACT-090 (with the
  owner's review when it changes behaviour), add a fixture, then change the
  implementation. Rust's current behaviour is not the answer by default.

The differential run generates bounded random read sets over the fixtures'
models (depth, binds, fields, pages, limits, including invalid ones) and feeds
them through the Python and TypeScript bindings, comparing canonical results,
diagnostic codes and paths. It runs in CI with a fixed seed and nightly with a
fresh one. It checks binding fidelity; contract gaps it reveals go through the
second rule above.

### 7.4 Existing TypeScript that reimplements logic

In the areas this design touches, the TypeScript modules are bindings over the
Rust core: `src/table-authoring`, `src/table-deployment`, `src/table-migration`,
`src/access` and `src/adapters/graphql` each wrap a Rust engine through a
`*-rust-default.ts` module. This design adds no TypeScript logic.

One adjacent module reimplements logic in TypeScript:
`scripts/actions-reference/` (40 files, about 1,700 lines), a transactional
action reference consumer used as host-only qualification tooling over
PostgreSQL, run by `tests/actions-reference/*.test.ts`. It is outside read
sets. Recommendation: keep it as test tooling until UMF's Rust executor passes
`fixtures/actions` and `fixtures/actions-tx` through both bindings, then retire
it; decide in the actions executor's design, not here (question 9).

This list comes from the module names and their imports in those directories,
not from an audit of all of `src/`. Other TypeScript in `src/` that reimplements
logic may exist and is not listed.

## 8. Slices and sizes

Sizes are estimates for one engineer who knows the code base. They do not
include review waits.

| # | Slice | Where | Size |
| --- | --- | --- | --- |
| 1 | Contract text, JSON schema of `umf.read-sets` 0.1.0, fixture schema and the eleven fixtures | UMF docs, `spec/`, `fixtures/` | 4 to 5 days |
| 2 | Admission in Rust: references, binds, domains, static bounds, versions; exported to Python | `umf-codegen`, Python bindings | 1 week |
| 3 | Executor in `umf_access`: one read-only lease, per-parent strategy, response assembly, byte bounds, `umf.read-set-cursor/0.1` | `python/umf_access` | 1 to 1.5 weeks |
| 4 | Fixture adapter on PostgreSQL 18 in CI | UMF tests | 3 to 4 days |
| 5 | Batched child lowering (`= ANY` with a per-parent limit) | Weft | 1 to 2 weeks |
| 6 | `readSet` request kind in the SDK transport; generated typed methods | `umf_access`, `umf_codegen`, TypeScript SDK | 1 week |
| 7 | GraphQL mapping both ways and the in-memory executor, in Rust | UMF core | 1 week |
| 8 | Bindings: export admission, GraphQL mapping, decoding and the in-memory executor to the Python wheel and to WebAssembly; thin TypeScript wrappers; fixture runners in Bun and Chromium | bindings, `src/`, `tests/` | 1 week |
| 9 | Differential run across bindings (section 7.3) in CI and nightly | UMF tests | 2 to 3 days |
| 10 | Consumer: serve read sets as page operations; migrate `studio_page` | Consumer host | 3 to 5 days |

Slices 1 to 4 make the feature usable on any host (about 3.5 to 4 weeks).
Slice 5 removes the per-parent statements. Slices 6 and 7 can run in parallel
with 5; slices 8 and 9 follow 7. Total about 7 to 9 weeks of work.

## 9. Risks

- **Weft batching with per-parent limits** needs a window or lateral form that
  Weft's PostgreSQL lowering does not have today. If it slips, slice 3's
  per-parent strategy still runs in one transaction; only the statement count is
  worse.
- **`REPEATABLE READ` on the managed PostgreSQL service** is assumed to behave as
  PostgreSQL 18 does. It is not verified on that service.
- **Byte refusals on real pages.** A page whose rows are large (stored documents)
  can refuse where it used to load slowly. The remedy is `fields`, which is why
  narrowing is in 0.1.

## 10. Not verified

- The statement counts in sections 1.2 and 6 are computed from CONTRACT-081's
  budget table and the consumer's code, not measured.
- The 10 MiB figure is the example's 256 KiB document cap times 40 apps, an upper
  bound, not a measurement.
- Nothing here has been run. No fixture exists yet.

## 11. Questions for the owner

| # | Question | Recommendation |
| --- | --- | --- |
| 1 | Where do read sets live: a new `umf.read-sets` vocabulary, a member of `umf.tables`, or the app studio's page vocabulary? | A new UMF vocabulary (section 2.1). It versions on its own and keeps reads beside their rules |
| 2 | One `REPEATABLE READ` transaction for the whole first call, or statement consistency per node? | One transaction. It is the only way a page shows one state, and it costs nothing extra on a read-only lease |
| 3 | Must 0.1 batch children in one statement, or may it run per parent inside the transaction? | Allow both; ship per parent first; batch in slice 5. The fixtures fix the result, not the strategy |
| 4 | On too many bytes: refuse the whole response, or return a partial tree with cursors? | Refuse whole, naming the path. Rows are already bounded statically, so this only happens with large values, which `fields` fixes |
| 5 | Any server-side cache in 0.1? | No. `etag` only. A per-person cache needs a change signal that respects row rules, which does not exist |
| 6 | Does UMF own the GraphQL mapping, or do hosts? | UMF owns the two pure functions and their fixture, in Rust, reached from Python and TypeScript; no executor. Otherwise each host maps differently and the same page reads different trees |
| 7 | May a page narrow a read set at call time (fewer fields, smaller pages)? | No, not in 0.1. Every shape is reviewed source; a narrower page uses another read set |
| 8 | Does UMF want a `batch` audience read set (for jobs), or only `person`? | Only `person` in 0.1. Jobs already use single reads under the batch role |
| 9 | `scripts/actions-reference/`, a TypeScript reimplementation of action execution used as qualification tooling: keep or retire? | Keep as test tooling until the Rust executor passes `fixtures/actions` and `fixtures/actions-tx` through both bindings, then retire; decide in the actions executor's design |
| 10 | This design assumes UMF's TypeScript is the Rust core compiled to WebAssembly with a thin TypeScript package, and that no hand-written TypeScript implementation of read sets is kept in parallel. Is that right? | Yes: one Rust implementation, every binding run against the same fixtures (section 7.1). A parallel TypeScript implementation would add about 1.5 to 2 weeks and a second code base to keep in step |
