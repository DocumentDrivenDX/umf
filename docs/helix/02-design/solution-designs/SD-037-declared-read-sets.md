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
    - id: CONTRACT-087
      kind: informed_by
---

# SD-037: Declared read sets, one per-person snapshot as pure functions

**Status:** proposed, design only. Nothing here is implemented. The exact rules
are proposed in [CONTRACT-090](../contracts/CONTRACT-090-declared-read-sets.md).
[ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md) decides, once for every design, that UMF is pure functions, the
language interfaces, the C ABI, the fixture format and runner, the native-failure
classifier, the reference store and the retirement of parallel code. This design
follows it and adds only what is specific to read sets. Acceptance is gated on the PostgreSQL 18 and Lakebase runs
in section 8.

## 1. The problem

An application authored as a UMF document has pages. A page needs, in one
request, everything the signed-in person may see for that screen: for example,
the person's teams with their members, and the person's apps with each app's
latest version. UMF can describe each of those reads. It cannot describe the page.

### 1.1 What exists

| Surface | What it gives | Why it is not enough |
| --- | --- | --- |
| `umf.table-operation/0.1` read ([CONTRACT-079](../contracts/CONTRACT-079-unified-python-access.md), "Declared native table operation candidate") | One table, declared fields, `where`, `orderBy`, a `page` result with a keyset cursor, `maxRows` 1 to 1000, under the person's row rules | One table per call. A page with children needs one read per parent row |
| `weft.pg-select/0.1` fixed query ([CONTRACT-081](../contracts/CONTRACT-081-table-lifecycle.md), "Fixed typed PostgreSQL query source") | Joins and aggregates in reviewed SQL | Flat rows, "no caller-selected pagination", at most 1000 rows, and it needs an author who writes SQL. A declaratively authored application has none |
| GraphQL ([CONTRACT-009](../contracts/CONTRACT-009-graphql-sdl.md), [CONTRACT-044](../contracts/CONTRACT-044-ddd-graphql.md)) | Schema projection to and from SDL | No selection is served. The consumer's managed host serves no GraphQL |

### 1.2 Evidence from a consumer

A consumer host ran an app studio's records (teams, team members, apps, app
versions) as four UMF tables with person row rules. It ran with no Node process,
on a local PostgreSQL 18 and on a managed application host backed by Lakebase.
The evidence below is from consumer commit `9147b4a3`,
`examples/studio-records/studio_records/operations.py`.

- **The page cannot call table reads on the managed host,** which exposes only
  the application's operations. So the page's view became a hand-written Python
  operation, `studio_page`.
- **`studio_page` issues 2 + T + A reads** for T teams and A apps: teams, apps,
  then members per team and the latest version per app. Each is its own
  transaction. By CONTRACT-081's budget ("Ordinary read, page or count: 8"),
  10 teams and 40 apps cost 52 reads and 416 statements.
- **The reads do not see one state.** A version saved between two reads appears
  for one app and not for another on the same page.
- **Cursors are followed with no total bound** (a `while True` loop until the
  cursor is empty).
- **Reads return more than the page uses.** The latest-version read returns the
  whole version row, including the stored document (capped by that example at
  256 KiB), to show one number. For 40 apps that is up to 10 MiB, an upper bound
  from the cap rather than a measurement.
- **Every page needs such code,** which an authoring tool cannot produce or review.

The earlier path read a "worker snapshot": every row of every table, filtered by
the studio's JavaScript. That shape (read everything, then filter) is rejected in
section 3. A read-set response should be the only row input a host hands to the
app vocabulary's evaluator (the umf.app design, CONTRACT-092, in review).

### 1.3 What a fix must keep

- Row rules stay in PostgreSQL. Neither UMF nor the host decides who sees a row.
- Paging stays keyset paging with bound cursors.
- No SQL comes from a page or from runtime input. Every statement comes from Weft
  lowering reviewed source.
- No silent truncation: a response is complete, or says where it stops, or refuses.
- UMF supplies only pure functions. The host owns the connection, the transaction
  and execution.

## 2. The proposal

A module declares **read sets**: named trees of its own declared reads. UMF and
Weft turn a read set and its inputs into **one SQL statement**. The host runs that
statement as the person and hands the result back to UMF. UMF turns it into the
nested response with cursors, or into a refusal.

### 2.1 Where it lives

A new module-scope vocabulary, `umf.read-sets` 0.1.0, lives at
`module.extensions["umf.read-sets"]`, beside `umf.tables`. It references the same
module's `umf.table-operation/0.1` reads by ID and declares no table, rule or SQL
of its own. `umf.tables` 0.1.0 is unchanged.

### 2.2 The shape

```json
{
  "readSets": [
    {
      "id": "studio_page",
      "parameters": [],
      "nodes": [
        {
          "name": "teams", "read": "list_teams",
          "fields": ["team_id", "team_name"], "page": 50,
          "children": [
            {"name": "members", "read": "list_members",
             "bind": {"tm_team": {"parent": "team_id"}},
             "fields": ["tm_principal", "tm_role"], "page": 50}
          ]
        },
        {
          "name": "apps", "read": "list_apps",
          "fields": ["app_id", "app_name", "app_team", "app_owner"], "page": 50,
          "children": [
            {"name": "latest", "read": "list_versions",
             "bind": {"ver_app": {"parent": "app_id"}},
             "fields": ["ver_number"], "page": 1, "more": "omit"}
          ]
        }
      ]
    }
  ]
}
```

Field names are shown short; the source uses exact core `Ref`s.

| Member | Meaning |
| --- | --- |
| `id` | Stable identity, unique in the module. The source digest identifies the version; a read set has no separate version |
| `parameters` | Typed inputs, as `umf.table-operation/0.1` parameters |
| `nodes[].read` | A person read of the same module (`page`, `many`, `one` or `optional`) |
| `nodes[].bind` | Binds each read parameter once: `{"parent": field}`, `{"input": parameter}` or a literal. Domains must be equal, with no coercion |
| `nodes[].fields` | A subset of the read's fields. A `page` read's cursor key fields are always returned |
| `nodes[].page` | Rows per collection per parent, 1 to the read's `maxRows` |
| `nodes[].more` | `cursor` (default) returns `next` when more rows exist. `omit` returns `more:"omitted"` instead, never silence |
| `nodes[].children` | Nested nodes, evaluated for each returned parent row |
| `maxBytes` | Optional, 1 to 8,388,608; default 8,388,608 |

**Static bounds, at admission.** The row bound is the sum over nodes of the
product of `page` along each node's path. It must not exceed 10,000. For the
example it is 50 + 50 × 50 + 50 + 50 × 1 = 2,650. Depth is at most 4, and there
are at most 16 nodes. So a response cannot grow too large through row count. It
can only grow through large values, and `maxBytes` refuses those.

### 2.3 The pure functions

| Function | In | Out | Owner |
| --- | --- | --- | --- |
| `admitReadSet` | Source | Admitted read set, or diagnostics | UMF core |
| `lowerReadSet` | Admitted source, read-set ID, inputs, optional decoded cursor | One statement text and its typed parameters | Weft |
| `decodeReadSetResult` | Admitted source, read-set ID, inputs, the statement's single result value (bytes), cursor secret | Nested response with `next` cursors, or a refusal with a path | UMF core |
| `encodeCursor`, `decodeCursor` | Cursor payload and secret, or token and secret | Token; or payload, or `INVALID_CURSOR` | UMF core |
| Native-failure classification | Native error | The shared classifier's name and code. For `DENIED`, the node path from the lowering's table map. A serialization or recovery conflict (SQLSTATE `40001`, for example on a replica) gets the classifier's retryable-failure name and maps to `BUSY`; it is never confused with the unique-violation name, which a read cannot produce | UMF core (shared classifier) |

None of these functions opens a connection, reads a clock or keeps state between
calls. Each is one operation in the core's operation table, reached through the
interfaces and the C ABI of ADR-010.

**The one statement.** Weft lowers the tree to one `SELECT` that returns one
value. It uses nested `jsonb_agg` over `LATERAL` subqueries, one per node. Each
subquery has its read's declared predicate and order, `LIMIT page + 1`, and is
correlated to its parent through `bind`. PostgreSQL applies each table's row
policy inside each subquery.

Every value is rendered in the core's canonical text carrier inside the JSON.
These are the same carriers as `umf.access/1` (`integerToken`, `decimalToken`,
`uuid`, timestamps) plus CONTRACT-081's hexadecimal float8. So the host passes
bytes and no driver converts types. The existing `pg18-read-frame/0.1` guard
(CONTRACT-079) fails the statement natively before an oversized frame is
returned.

One statement is one snapshot under any isolation level, so a page shows one
state without a held lease. Whether Weft can lower this today is not verified
(section 9).

**A single read is a one-node read set.** The same lowering and decoder serve
it, so there is one read path and one cursor token. Until ADR-010 decision 6
retires the Python read logic in `umf_access`, `umf.table-cursor/0.1` and the
read-set cursor coexist; `umf.table-cursor/0.1` belongs on ADR-010's retirement
list so its end is recorded in one place.

### 2.4 What the host does

The host (for the consumer, batten) does the following:

- authenticates the person;
- decides which read sets a page may call;
- opens the connection as the person (CONTRACT-079 session identity, or
  CONTRACT-087's signed identity);
- runs whatever lifecycle check it runs for single reads;
- executes the one statement;
- calls `decodeReadSetResult` and returns the response.

Display names for principals, and host facts such as "who am I", go beside
`data`, not inside it. Weft owns the statement. UMF owns the other functions in
section 2.3.

### 2.5 Row rules

- A read set adds no visibility. Each subquery is filtered by its own table's
  SELECT policy for this person.
- A child row is not visible because its parent is. A team the person sees may
  have member rows the person does not see; those are absent.
- Children are correlated only to returned parent rows, so a hidden parent yields
  no children.
- Admission refuses a read of another module and a batch read. Inputs bind only
  declared parameters, and `fields` only narrows.

### 2.6 Cursors and continuation

- A collection that stopped early returns `next`, an opaque token under
  HMAC-SHA256 with the host's secret. Its payload binds:
  - the module, read-set ID and node path;
  - the parent key, for a child;
  - the input digest and page size;
  - the source digest, principal and policy-scope digest;
  - the key tuple of the last returned row.

  Cursors are deterministic for the same payload and secret.
- To continue, the host passes the decoded cursor to `lowerReadSet`, which lowers
  only that node and its children, from that key. This is a new statement, so the
  response says `consistency:"continuation"`.
- A cursor from another person, source, policy scope or read set is
  `INVALID_CURSOR`.
- A child cursor whose parent row is no longer visible returns an empty
  collection, because the correlated subquery finds nothing.

### 2.7 How a page asks

A page names a read set and passes inputs. Fields, filters, depth and page sizes
are in the reviewed document. On the wire this is a fourth request kind of
`umf.access/1`, after `read`, `apply` and `apply_batch`.

Request:

```json
{"contract": "umf.access/1", "schema": "<source digest>", "kind": "readSet",
 "readSet": "studio_page", "inputs": {}}
```

Response:

```json
{"schema": "<source digest>", "readSet": "studio_page", "consistency": "snapshot",
 "data": {
   "teams": {"items": [{"team_id": "t-1", "team_name": "Platform",
                        "members": {"items": [{"tm_principal": "p1", "tm_role": "admin"}]}}]},
   "apps": {"items": [{"app_id": "a-1", "app_name": "Timesheets", "app_team": "t-1",
                       "app_owner": "p1",
                       "latest": {"items": [{"ver_number": "000003"}], "more": "omitted"}}],
            "next": "<cursor>"}}}
```

A source drift is `SCHEMA_MISMATCH`, as for any request. Caching is the host's
choice. Responses differ per person, so no shared cache is safe.

### 2.8 GraphQL

This subsection is non-normative. A read set corresponds to a persisted GraphQL
query with a fixed selection: root fields with `first`, object fields along
`bind.parent`, and connections for `more:"cursor"`. 0.1 specifies no mapping
function. The consumer's managed host serves no GraphQL, and offering a page two
ways to read the same tree is a cost with no current user.

## 3. Alternatives rejected

| Alternative | Why not |
| --- | --- |
| A hand-written operation per page, as now | 2 + T + A reads in as many transactions, no single state, no bound, and code the authoring tool cannot produce |
| A page calls table reads directly | The managed host does not expose them, and the browser would make the N + 1 trips |
| Serve GraphQL | The host's locked module set has no GraphQL executor, and ad hoc selections need runtime cost limits instead of admission bounds |
| One `weft.pg-select/0.1` query per page | Flat rows, no paging, at most 1000 rows, and SQL from an author who does not exist |
| Read all rows, filter in the host | Visibility would be decided outside the row rules by a second evaluator, which reads everything to show a little |
| An execution state machine in UMF that issues one read per node in a held lease | UMF owns no execution, and one lowered statement gives one snapshot without a lease |
| A fifth member of the `umf.tables` payload | Its four members are required, and unknown members block interpretation |
| Per-person snapshot tables kept by triggers | Write amplification, per-person storage, and staleness when rules or memberships change |
| The tree in the studio's `umf.ux` vocabulary | Its meaning would be one tool's code, while reads and row rules are UMF's |

## 4. Compatibility and versioning

- Core 0.10.0, `umf.tables` 0.1.0 and `umf.table-operation/0.1` are unchanged.
  Without `umf.read-sets`, nothing changes.
- `umf.read-sets` 0.1.0 is a new registered vocabulary. Unknown versions and
  members are preserved and block interpretation.
- `umf.access/1` gains the request kind `readSet`. A host without it answers
  `UNSUPPORTED`, an existing code.
- The admission diagnostics `READ_SET_REFERENCE`, `READ_SET_BIND` and
  `READ_SET_BOUND` join the `umf.tables` diagnostic set in
  `crates/umf-codegen/src/tables/`, where `TABLES_POLICY_CYCLE` is defined.
- The vocabulary ships as proposed and is not selectable until section 8's gate
  passes. A release that ships code gets a `CHANGELOG.md` entry; this
  design-only change adds none.
- `umf_codegen` refuses a selected read set explicitly until generated methods
  exist.

## 5. Migration of the consumer's `studio_page`

1. Add the read set of section 2.2 to the module. `list_teams`, `list_members`,
   `list_apps` and `list_versions` are used as declared, including the
   descending `list_versions` (decision 2 in section 11).
2. Delete `studio_page` and its `DECLARED` entry; the host serves the read set.
3. The page reads `data.teams.items[]` and `data.apps.items[]`, follows `next`
   past 50, and shows `latest.items[0].ver_number`.
4. Three things move out of the read:
   - `me`, which the host adds beside the response;
   - the mapping from role to display name, also the host's;
   - `int(ver_number)`, which the page does until derived values exist.
5. The consumer's two-person hosted test keeps its case: the second person's call
   returns empty `teams` and `apps`.

For 10 teams and 40 apps, the result is one statement instead of 52 reads, under
2 KiB of version data instead of up to 10 MiB, and no Python. These figures are
computed, not measured.

## 6. Conformance fixtures

The fixtures live in `fixtures/read-sets/` in ADR-010's one fixture format (an
operation name, the input, and the expected result or diagnostic codes) and run
on its one runner. Read sets add no fixture format of their own. The input of a
database case carries its setup as data:

- records and row rules;
- the rows each person sees (`visible`);
- initial state and the read set;
- the call.

There are two kinds of check:

- **Pure checks, through every interface, with no database:** admission,
  cursors, and decoding a given statement result. Each execution fixture carries,
  as an oracle, the raw result the statement must produce.
- **Database checks, run by the host, which owns the connection, on PostgreSQL 18
  and on Lakebase:** install the rules, check `visible`, run the lowered statement, and
  compare its raw result with the oracle.

**No dependency on the reference store.** These fixtures carry their expected
rows and raw statement results as oracles. Read sets add nothing to ADR-010's
in-memory reference store, require none of it, and size none of it.

| Fixture | What it proves | Example case |
| --- | --- | --- |
| `studio-page.json` | The section 2.2 tree for two people | `p1` admins `t-1` with apps `a-1` and `a-2`; `p2` owns `t-2`. `p1` gets `teams:[t-1]` with `members:[p1]`, and `apps:[a-1,a-2]` with latest versions 3 and 1. `p2` gets only `t-2` |
| `child-row-rules.json` | A visible parent does not expose its children | `t-1` has members `p1` and `p3`, and the member rule is "names me": `members` is `[p1]`, with no `next` |
| `hidden-parent.json` | A hidden parent yields nothing | App `a-9` is in a team `p1` cannot see and has versions: `a-9` is not in the response. The assertion is on the response only |
| `paging-and-cursors.json` | Pages and cursor binding | 120 apps, page 50: 50 with `next`, then 50 with `next`, then 20. The second cursor sent by `p2`, or after a source change, is `INVALID_CURSOR`. A child cursor for `t-1`'s members continues only `t-1` |
| `cursor-parent-gone.json` | Continuation after the parent disappears | A child cursor for `t-1`'s members, sent after `p1` loses sight of `t-1`, returns an empty collection |
| `cursor-keys.json` | Key fields returned without being listed | `fields` omits `app_id` on a page read; `app_id` is still in every item |
| `ties.json` | Order with equal sort values | Children are ordered by a non-unique field. The key suffix decides, and the order is stable across continuation |
| `more-omitted.json` | `omit` is visible | 7 versions, page 1: one item and `more:"omitted"` |
| `one-optional.json` | Singleton nodes | `optional` with no row gives `null`. `one` with two rows gives the classifier's cardinality code, with the path |
| `denied.json` | Native denial versus hidden rows | A table without a SELECT grant gives `DENIED` with that node's path. Hidden rows elsewhere are absent, not denied |
| `inputs.json` | Parameters | A missing input is `INVALID` with its path; `null` for a required text is `INVALID` |
| `carriers.json` | Typed values through PostgreSQL | integer, decimal, uuid, timestamptz, date, null and non-ASCII text: the canonical bytes equal the oracle on PostgreSQL 18 and on Lakebase |
| `byte-limit.json` | Whole refusal | `maxBytes` 2048, with values totalling 3000 octets: `LIMIT_EXCEEDED` with path `/apps/items/2`, and no `data` |
| `admission.json` | Static refusals | Depth 5; 17 nodes; a row bound of 10,050; a text parent bound to an integer parameter; a foreign read; a batch read; an unknown field; a child with no parent bind |
| `migration-during-call.json` | No stale success across a migration | A migration commits while the host's call waits on its lifecycle check: `SCHEMA_MISMATCH` or `BUSY`, never a success against the old head. Database check only |

## 7. Sizes for the smallest studio slice

The smallest slice is a read-only declared app screen first, on two tracks:

- **Track 1, rules:** the `where` row rule first (SD-035), then memberships.
- **Track 2, reads:** the lowering spike below, then read sets (this design).

Then `tx/2` writes, then the `umf.app` interpreter. The order is the owner's
to confirm (question 6). The sizes are estimates for one engineer, without review
waits.

| # | Work | Owner | Size |
| --- | --- | --- | --- |
| 0 | **Spike, before anything else.** Hand-write the one statement for `studio_page`. Run it on PostgreSQL 18 and on Lakebase as two people. Check that each table's row policy applies inside each `LATERAL` subquery and that the canonical carriers survive | UMF, with a batten worker for Lakebase | 2 to 3 days |
| 1 | Contract text, schema, and the fifteen fixtures with oracle results | UMF | 4 to 5 days |
| 2 | `admitReadSet` in the core, through the wheel and WebAssembly interfaces | UMF | 1 week |
| 3 | `lowerReadSet`: one statement with `LATERAL`, `jsonb_agg`, `LIMIT page + 1` per node, canonical carriers, and cursor continuation | Weft | 1.5 to 2 weeks, the low end, since no such lowering exists today |
| 4 | `decodeReadSetResult` and the cursor codec in the core | UMF | 1 week |
| 5 | The gate runs (section 8) | batten workers, with the one gate harness | 2 to 3 days |
| 6 | Serve `readSet`, run the statement, call the decoder; migrate `studio_page` | batten | 3 to 5 days |

That is about 4.5 to 5.5 weeks in UMF and Weft after the spike, if the spike
passes, and about 1 week in batten.

## 8. Gates

- **Approval to build:** the design may be approved to build once the spike
  (section 7, row 0) passes. It does not wait for the implementation.
- **Selectable, and CONTRACT-090 promoted:** only when all of these pass:
  1. Every database fixture on PostgreSQL 18.
  2. The same fixtures on a Lakebase project, through the connection path the
     consumer host uses. This includes `carriers.json`,
     `migration-during-call.json`, and a check that the one statement returns one
     consistent state under the person's role and RLS.
  3. `migration-during-call.json` decides the statement order the host must use
     for its lifecycle check. That order is then written into CONTRACT-090.
- **Who runs them:** batten workers run the gates, on PostgreSQL 18 and on
  Lakebase, with the one test-only database gate harness shared by all the
  designs and the same corpus version. Where that harness lives is an open
  question (question 7). CI cannot reach Lakebase, so the Lakebase result is a
  recorded run attached to the PR, not a CI artifact. The PostgreSQL 18 result
  is kept as a CI artifact once the harness runs in CI.

## 9. Risks

- **The lowering.** Weft has no `LATERAL` or per-parent `LIMIT` lowering today
  (from reading, not verified). If it slips, nothing else in this design works:
  there is deliberately no per-node fallback in UMF.
- **Plan quality.** How one nested statement performs over large trees on
  Lakebase is unmeasured.
- **Byte refusals on real pages** whose rows hold large values. The remedy is
  `fields`.

## 10. Not verified

- The statement counts and the 10 MiB bound in sections 1.2 and 5 are computed,
  not measured.
- Whether the consumer's existing single reads have ever run on Lakebase with
  `REPEATABLE READ READ ONLY`. This design no longer needs that setting.
- Nothing here has been run, and no fixture exists yet. The spike in section 7
  is the first run.

## 11. Decisions and questions

Questions that concern every design are in ADR-010.

Settled by the authors, as the review recommended:

| # | Decision |
| --- | --- |
| 1 | Read sets live in a new UMF vocabulary, `umf.read-sets` (section 2.1) |
| 2 | Page direction follows CONTRACT-081's keyset rule: directions may mix, with the complete Key as suffix. The consumer's descending `list_versions` already runs that way. This change amends the CONTRACT-079 sentence that said "ascending" |
| 3 | A single read is a one-node read set with one cursor token; `umf.table-cursor/0.1` retires with the Python read logic (section 2.3) |
| 4 | Too many bytes refuses the whole response, with the path |
| 5 | A page cannot narrow a read set at call time |

Open, for the owner:

| # | Question | Recommendation |
| --- | --- | --- |
| 6 | Slice order: a read-only declared app screen first, on two tracks (the `where` rule then memberships; the spike then read sets), then `tx/2` writes, then the `umf.app` interpreter? | Yes, as in section 7 |
| 7 | Where does the one database gate harness live, given that batten workers run it on PostgreSQL 18 and Lakebase? | One test-only harness in UMF's repository, run by batten workers against the same corpus version |
