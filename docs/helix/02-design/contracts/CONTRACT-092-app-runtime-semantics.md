---
ddx:
  id: CONTRACT-092
  type: contract
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: SD-038
      kind: informed_by
    - id: ADR-009
      kind: informed_by
    - id: CONTRACT-081
      kind: references
    - id: CONTRACT-087
      kind: references
    - id: CONTRACT-091
      kind: references
    - id: CONTRACT-093
      kind: references
    - id: CONTRACT-900
      kind: references
    - id: CONTRACT-911
      kind: references
    - id: CONTRACT-912
      kind: references
    - id: CONTRACT-913
      kind: references
    - id: CONTRACT-914
      kind: references
---

# CONTRACT-092: App runtime semantics for `umf.app`

**Package:** `umf.app` 0.1.0, as the studio registers it today, with the action
handler profile `{id: "umf.app", version: "0.1.0"}` (handler `steps:<action id>`).
**Status:** proposed. Nothing in UMF implements it.

This contract says what an app document means when it runs: which rows a person sees,
what each derived value is, what an action does, what a check proves. It is written
from the studio's JavaScript (`model.mjs`, `engine.mjs`, `steps.mjs`, `checks.mjs`,
`notify.mjs`, the semantic validator `semantics.mjs`) and its package text. Where that
code is ambiguous or looks wrong, the item is marked **[open: R-n]** and listed in
section "Open behaviour". Expressions are [CONTRACT-091](CONTRACT-091-app-expression-language.md).
The corpus that proves an implementation is [CONTRACT-093](CONTRACT-093-app-conformance-corpus.md).
This contract, not the studio's JavaScript and not UMF's Rust core or its language
interfaces, is the authority. A disagreement among them that it does not settle is a bug
in this contract.

## Scope

In scope, with runtime meaning: `roles`, `identity`, `derived`, `access`,
`foreignKeys`, `samples`, `checks`, `actionSteps`, `dataSteps`, and `channels` as far as
notify steps use them. Also the parts of `umf.ux` and `umf.connect` that evaluate
expressions or change rows (section "Other vocabularies").

Kept and validated, with no runtime meaning here: `name`, `description`, `useCase`,
`version`, `template`, `variantOf`, `owner`, `visibility`, `tags`, `fieldTypes`,
`product`, `backlog`, and the presentation half of `umf.ux`.

Out of scope, and left to the host: `schedules` (when to run; the run itself is an
ordinary action run as the app), `sources` (rows read from a data catalog as the
person), the delivery of messages, HTTP calls of `umf.connect`, AI asks, history and
undo, and the studio's authoring operations.

## The model

- **Rows.** A row is a mapping from each field's `name` to a value, as CONTRACT-091
  values. Field names are unique within a record.
- **Key.** A record's key field is the first field of its primary key, or of its first
  key when none is primary, or its first member when it has no key. Only that one field
  is used, even for a composite key **[open: R-1]**. `$key` is `text` of its value.
- **Relationships.** `foreignKeys` names, for each core relationship, the field of the
  source record holding the target's key. A relationship without one is an error
  (`APP_FK_MISSING`). `related` follows only relationships that have one.
- **Values from the store.** Rows come from the store as the store holds them. Sample
  rows are converted by field type: `decimal` and `float` by `Number`, `integer` by
  truncating `Number`, `boolean` as `true` or text `"true"`; other types unchanged.

## Inputs every run needs

A conforming run is a function of these inputs only. An implementation MUST NOT read
anything else.

| Input | Notes |
| --- | --- |
| The document | One app document; its `umf.app` payload, modules and `umf.actions` actions |
| The rows | Every row of every record, in the order below |
| The identity | `{id, name, email, roles, key, attributes}`, or none |
| The clock | An RFC 3339 instant. For checks: the check's `clock`, else `samples.clock` |
| The key source | Fresh keys for created rows, given as data: a namespace and a starting counter, or a list of keys. The run consumes them in minting order and reports which it used; running out refuses with `KEYS_EXHAUSTED` (proposed). The JavaScript calls a function using the time and a random number **[open: R-2]** |

**Interface shape.** Every operation in this contract is a pure function from these
inputs, as data, to a result, as data: no callbacks, no reads from the host, no state
kept between calls except an optional compiled form of the document that is itself
data. An interpreted action is one call. The host reads the rows in its transaction,
passes them in, and gets back the outcome, the keyed writes in order, and the messages;
it then applies the writes in the same transaction. The core applies its own writes to
its copy of the rows, so later steps see earlier ones without calling back. This shape
is what lets one Rust core be exposed unchanged to every language interface: the
Python package, the WebAssembly that TypeScript uses, and the C ABI that Go uses.

**Row order.** Rows of a record are in ascending key order, comparing typed values
exactly and text by code point. The JavaScript uses insertion order in memory and the
database's collation in PostgreSQL, so its two stores already disagree **[open: R-3]**.

## Scopes

An expression reads named roots. Each context gives some of them.

| Root | Value |
| --- | --- |
| `user` | `{id, name, email, roles, key, row}` merged with the identity's `attributes`, which may replace any member except `row` **[open: R-4]**. `row` is the identity record's row whose key is `key`, or null. Null when there is no identity |
| `app` | `{name}` |
| `row`, `item`, `outer` | The current row; see CONTRACT-091 "Item scope" |
| `params`, `param` | The action's parameters: an entity parameter as its row, a value parameter as given |
| `created` | In action steps: `created.<step id>` is the first row that step created |
| `record`, `selection`, `input` | Accepted by validation for screens. Not given by any runtime context here **[open: R-5]** |
| `cell`, `week`, `move`, `reject`, `assign` | `umf.ux` placements only; see "Other vocabularies" |

Every context also gives the data scope that `rows` and `related` read, and the clock.

| Context | Roots | Data seen by `rows`/`related` | An error means |
| --- | --- | --- | --- |
| Derived value | `user`, `app`, `row` | All rows | The value is null |
| Access `when` | `user`, `app`, `row` | All rows, with derived values | Not visible |
| Precondition | `user`, `app`, `params` | All rows, with derived values **[open: R-6]** | The precondition fails with its code |
| Step `where` | `user`, `app`, `params`, `created`, `row` | All rows | The row is not kept **[open: R-7]** |
| Step value | as `where` | All rows | `STEP_INVALID` |
| Notify `to` and values | as `where` | All rows | `STEP_INVALID` |
| Check `assert` | `user`, `app` | Visible rows only | The check step fails |
| Check `bind` | `user`, `app` | Visible rows only | The check step fails |

## Reading: derived values and access

The snapshot for an identity is computed so:

1. **Load.** Read every row of every record.
2. **Pass 0.** For each record in document order, for each row in row order, compute the
   row's derived values in `derived` declaration order. Each value is evaluated with
   `row` holding the stored fields and the derived values computed so far for this row,
   and with the data scope holding the rows as loaded. An error gives null.
3. **Passes 1 and 2.** Repeat step 2 twice more. In these passes the data scope is the
   rows as computed so far. A record's rows are replaced when its pass finishes, so a
   record later in document order sees this pass's values of an earlier record, and an
   earlier record sees the previous pass's values of a later one **[open: R-8]**.
4. **Access.** A row of a record with no access rules is visible to everyone, with or
   without an identity. A row of a record with rules is visible when some rule names a
   role the identity has and the rule has no `when` or its `when` is truthy for that
   row. The data scope is every row with derived values, visible or not **[open: R-9]**.

So derived values chain correctly through at most three steps across records; a
longer chain gives the value of an incomplete pass, and no diagnostic says so.
Derived values are never stored.

A derived value may summarise rows the person cannot see, such as an invoice total over
lines they cannot list. That is intended in the package text. It also means a derived
value can reveal a count or a sum over hidden rows **[open: R-9]**.

## Acting

### Authorization, parameters, preconditions

An action runs in this order, and stops at the first refusal:

1. **Known action**, else `ACTION_UNKNOWN`.
2. **Authorization.** `authorization.kind` must be `roles` and name a role the identity
   has, else `FORBIDDEN`. Any other kind refuses.
3. **Key minting.** For a recipe with a `create`, a value parameter for the created
   record's key field that is missing or `""` is given a minted key.
4. **Parameters**, in declaration order:
   - An entity parameter must name, by `$key`, a row of its target record that the
     identity can see, else `NOT_FOUND`.
   - A required value parameter must not be missing, null or `""`, else `REQUIRED`
     (except a create's key, minted above).
   - A given value parameter with a field must fit the field's type, else `INVALID`:
     numbers must parse and be whole for `integer`, and be above a declared range
     minimum; `date` must match `YYYY-MM-DD`; `timestamp` must parse by the host's
     date parser **[open: R-10]**; `boolean` must be a boolean or `"true"`/`"false"`;
     other types must be one of `allowedValues` when it has any. No maximum, length or
     pattern facet is checked **[open: R-11]**.
5. **Preconditions**, in order. Each `rule` is evaluated; if it is not truthy the action
   refuses with the precondition's `failure.code` and `failure.message`.

These checks read a snapshot taken before any write.

### Recipe effects (`graph-write` 1 and 2)

Effects run in order, inside the store's transaction:

- `create`: a row of the record with each assigned field, coerced by field type, and
  every other field null. A duplicate key is `DUPLICATE_KEY`.
- `set`: assigns fields of the row named by an entity parameter, or of a row created
  earlier in this action. Under `graph-write/2`, an assignment from an optional
  parameter that the call did not include is skipped.
- `delete`: deletes that row.
- `link`, `unlink`: sets the relationship's foreign key field on the source row to the
  target's key, or to null.

Recipe effects do not check required fields, types of values from literals, or
visibility of rows created in this action. A store error stops the action and undoes it.

### Action steps (`umf.app` handler profile)

An action whose binding is `{kind: "handler", profile: {id: "umf.app", version:
"0.1.0"}, handler: {id: "steps:<action id>"}}` runs its `actionSteps` entry after steps
1 to 5 above. The steps run in order in one transaction. Before each step the snapshot
is computed again, so each step sees the writes, derived values and visibility after
the steps before it.

| Step | Rows it works on | What it does |
| --- | --- | --- |
| `create` without `from` | One | Creates one row from `values` |
| `create` with `from` | Each visible row of `from` that `where` keeps | Creates one row per source row, with `row` as the source row |
| `update`, `delete` with `row.parameter` | The entity parameter's row | `NOT_FOUND` when the person cannot see it |
| `update`, `delete` with `row.created` | The row an earlier step created, found among all rows **[open: R-12]** | None when it is gone |
| `update`, `delete` with `where` | Each visible row of the record that `where` keeps | |
| `notify` | As update and delete | One message per row; see below |

For each value of a step: evaluate it with `row` as the row worked on, coerce it by
field type, and refuse with `STEP_INVALID` when it is NaN or fails the type check of
"Parameters", or with `REQUIRED` when it is null for a required field. On an update, a
value that is exactly `{"var": "params.<p>"}` or `{"var": "param.<p>"}` for an optional
parameter the call left out is skipped **[open: R-13]**. A create mints the key when the
values leave it null or `""`, sets every other field to null, and refuses with
`REQUIRED` for a required field left null.

**Bounds.** A step that would work on more than 256 rows refuses with `TOO_MANY_ROWS`
before it writes. This is the default `maxEntities` bound of a write frame. Any
refusal undoes every step. A step whose record does not exist, or an action with no
steps, is `STEP_INVALID`.

**Notify.** For each row: `to` evaluates to a recipient, or a list of them (nested lists
flattened; a row gives its `email`, else its `$key`; blanks dropped; each text trimmed
and kept once). More than 256 recipients for one row is `TOO_MANY_ROWS`. Each value
must be null (sent as `""`), a boolean, a finite number or text of at most 1,024 UTF-16
code units **[open: R-14]**, else `STEP_INVALID`. A row with no recipients sends
nothing. Messages are returned with the outcome, in step and row order, and the host
delivers them only after commit. A refusal returns none.

### Several runs at once

Running one action for each of a list of parameter sets is all or nothing: the runs go
in order in one transaction, each seeing the ones before; the first refusal undoes all
of them and says which run failed. An empty list is `REQUIRED`; more than 256 runs is
`TOO_MANY_ROWS`.

### Outcome

A run returns `{ok: true, created?, changed, notifications?}` or `{ok: false, code,
message, field?}`. `created` is the first row created. `changed` lists `{record, key}`
for every row written, in write order, with repeats. Message text is not normative;
codes, `field`, `created`, `changed` and notifications are.

## Data steps

`dataSteps` use the same steps with no parameters, on every row rather than visible
rows, with `user` as the person publishing. A step may touch at most 10,000 rows. A
notify step is `STEP_INVALID`. The host runs each data step once, in the transaction of
the release's data model change; recording which steps ran is the host's.

## Samples and checks

**Seeding.** A fresh store holds each record's sample rows, records ordered so that a
relationship's target comes before its source. Records bound to a catalog `source` get
no sample rows.

**Checks.** Each check runs on its own fresh store, at its clock. Its steps run in
order, each as the sample identity named by `as`. A step:

- with `assert` passes when the rule is truthy, evaluated with that identity's visible
  rows;
- with `action` runs the action with `params`, plus each `bind` entry evaluated with
  that identity's visible rows, and compares the outcome with `outcome`: `ok` (the
  default) needs success, `refused` needs any refusal, and a code needs a refusal with
  that code. When `notified` is an integer, the number of recipients over all messages
  must equal it.

A check stops at its first failing step. An exception in a step fails the step. Checks
never touch live data. Actions bound to other handlers run through the host's handlers;
on samples, `umf.connect` handlers answer with their declared samples.

## Validation

The semantic validator runs after the package's JSON Schema, with the whole document.
Its diagnostic codes are part of the profile, and CONTRACT-093 has cases for each:
`APP_ROLE_DUPLICATE`, `APP_ROLE_UNKNOWN`, `APP_ROLE_GROUP`, `APP_ROLE_NO_GROUPS`
(warning), `APP_REF`, `APP_DERIVED_DUPLICATE`, `APP_DERIVED_SHADOWS`, `APP_FK_OWNER`,
`APP_FK_MISSING`, `APP_SAMPLE_FIELD`, `APP_SAMPLE_REQUIRED`, `APP_SAMPLE_KEY`,
`APP_SAMPLE_VALUE`, `APP_SAMPLE_RANGE`, `APP_SOURCE_*`, `APP_STEPS_*`, `APP_STEP_*`,
`APP_DATA_STEP_ID`, `APP_CHECK_*`, `APP_CHANNEL_*`, `APP_NOTIFY_*`, `APP_SCHEDULE_*`,
`APP_BACKLOG_*`, and the expression codes of CONTRACT-091. A step's write must be
covered by a write frame of its action whose `maxEntities` is at least 256 for a step
that may touch many rows (`APP_STEPS_FRAME`).

The validator does not detect derived values that chain more than three steps, cycles
among derived values, or derived values read before they are computed **[open: R-8]**.

## Other vocabularies

These parts of `umf.ux` and `umf.connect` evaluate CONTRACT-091 expressions with this
contract's scopes. They confer no authority: a host MUST authorize every action run as
in "Acting", whatever a screen showed.

| Where | Extra roots | Meaning |
| --- | --- | --- |
| `umf.ux` placement `when`, value templates, navigation `param` | `row` (when on a row) | Whether to offer the action, what to show; never authorization |
| `umf.ux` placement `bind` with `from: value` | as above | The parameter's value, before "Parameters" checks it |
| Week grid placements | `cell`, `week` | A typed amount runs the region's create, change or remove placement on the cell's row |
| Schedule `move` placement | `move` (`start`, `end`, `day`, `minutes`, `hours`, `kind`) | The moved event's new times, snapped to the region's step |
| Queue reject and assign placements | `reject.comment`, `assign.to` | The person's comment, or the choice picked |
| `umf.connect` request values | `params`, `user`, `each` | Values of an HTTP request; the host sends it |
| `umf.connect` import `map`, `where`, `key` | `item`, `params`, `each` | Each item's field values; upsert or insert by `key`; at most 256 rows a run, as `TOO_MANY_ROWS`/`FILE_TOO_LARGE` |

The `umf.connect` failure codes (`CONNECTOR_UNBOUND`, `CONNECTOR_FAILED`,
`CONNECTOR_NO_SAMPLE`, `CONNECTOR_SIGN_IN`, `FILE_INVALID`, `FILE_TOO_LARGE`, `ASK_*`)
are valid check outcomes. Their causes are the host's.

## Lowering to UMF tables and actions

A host serving many people from a database MUST enforce visibility in the database, not
only in an evaluator over rows it has already read. So each construct is either
**lowered** to UMF's native forms, or **interpreted** by the evaluator inside the
transaction. A lowering is admitted only when it gives the same answer as this contract
for every input; otherwise the construct is interpreted or refused, never approximated.

| Construct | Lowered to | When it lowers | Otherwise |
| --- | --- | --- | --- |
| Access rule with no `when` | `memberOfRole` for each role, under `any` (CONTRACT-081, CONTRACT-087) | Always | — |
| Access `when` of `row.f == user.key` | `owner` on `f` | When the host's signed subject is the identity's `key` | Interpreted |
| Access `when` through a relationship, such as `some(related(r), row.g == user.key)` | `via` or `related` with `owner` | Path of 1 to 4 relationship steps with native foreign keys, no cycle | Interpreted |
| Access `when` comparing a field with a literal or a role-dependent value | A row rule kind UMF does not have today | — | Interpreted, or refused under the strict mode below |
| Derived values | None; never stored | — | Interpreted on read |
| Precondition | A `tx/2` `assert` with a `where` (CONTRACT-912), or a guarded single-row command (the studio's own lowering already does `==`, `!=`, `in`, `+`, `not`, `present` and `count(related)`) | Operators and types whose SQL meaning equals CONTRACT-091's for every input | Interpreted in the transaction, before any write |
| `graph-write` recipe effects | `tx/2` exact-key effects; `create` as `insert/1` | Always, given tx/2 | — |
| Step `update`/`delete` with `where` | `sets/1` `set`/`delete` with `limit: 256` and `on_limit: reject`; `TOO_MANY_ROWS` maps from `limit_exceeded` | `where` lowers, has an index-usable term, and every value is a constant or an input | Interpreted: the evaluator selects the rows and computes values; the host applies keyed writes in the same transaction |
| Step `create` with `from` | `insert/1` rows computed by the evaluator | Always interpreted for the values | — |
| Notify | `emit/1` (CONTRACT-913), one message per recipient per row, in recipe order | Always | — |
| Several runs at once | One tx/2 invocation per run, inside one outer transaction | Needs a batch form of tx/2 **[open: R-15]** | Interpreted |
| Checks | None | — | Interpreted on samples, in memory and on the native store |
| Data steps | A migration backfill (CONTRACT-081) | As steps | Interpreted in the migration's transaction |

**Strict mode.** A host profile MAY require that every access rule lowers, and refuse to
deploy a document otherwise, naming each rule that does not (`APP_ACCESS_NOT_NATIVE`,
proposed). Without it, an interpreted access rule only narrows what the native row
rules already allow; the native rule for that record is then its roles alone, and a
person reading the table directly sees more than the app shows **[open: R-16]**.

## Errors

Refusal codes are `ACTION_UNKNOWN`, `FORBIDDEN`, `NOT_FOUND`, `REQUIRED`, `INVALID`,
`DUPLICATE_KEY`, `TOO_MANY_ROWS`, `STEP_INVALID`, `CONNECTOR_UNBOUND`, the action's own
declared failure codes from preconditions, and the `umf.connect` codes above.
`ENGINE_LINK` and `ENGINE_EFFECT` are not refusals: the JavaScript throws them for a
relationship with no foreign key and for an unknown effect kind, which validation should
already have refused **[open: R-17]**.

## Limits

| Limit | Value | Source |
| --- | --- | --- |
| Rows one action step touches | 256 | Package text; `MAX_STEP_ROWS` |
| Runs in one all-or-nothing batch | 256 | `runActionEach` |
| Rows one data step touches | 10,000 | Package text |
| Recipients of one message | 256 | `MAX_RECIPIENTS` |
| Values in one message | 32 | Package text; not enforced by the engine **[open: R-14]** |
| Length of one message value | 1,024 | `MAX_VALUE_LENGTH` |
| Derived passes | 3 | `readSnapshot` |
| Rows read for one snapshot | None **[open: R-18]** | |

## Open behaviour

| Id | Behaviour today | Recommendation |
| --- | --- | --- |
| R-1 | Only the first field of a composite key is used | Refuse composite keys in `umf.app` 0.x with a diagnostic |
| R-2 | Minted keys use the time and a random number | The host supplies keys as data; corpus runs use a counter |
| R-3 | Row order differs between the two stores | Ascending key order, typed, text by code point |
| R-4 | Identity attributes can replace `id`, `roles` or `key` in `user` | Attributes go under `user.attributes`, or may not use those names |
| R-5 | `record`, `selection`, `input` pass validation but nothing provides them | Give them in the `umf.ux` contexts that use them, or drop them |
| R-6 | Preconditions see all rows, including rows hidden from the person; check asserts see only visible rows | Keep (uniqueness checks need all rows), and say so in the package text; a precondition's failure then reveals that a hidden row exists |
| R-7 | An error in a step's `where` drops the row silently | Refuse with `STEP_INVALID` |
| R-8 | Derived values take three passes, depend on declaration and record order, and silently stop at depth three | Order derived values by their dependencies, refuse cycles (`APP_DERIVED_CYCLE`), and drop passes; corpus cases record today's answers for chains of depth 1 to 4 |
| R-9 | Access `when` and derived values read hidden rows | Keep for derived values (by design). For access, keep, but a lowering must reproduce it, which RLS does only with definer functions |
| R-10 | `timestamp` parameters are checked by the host's date parser | Check with the RFC 3339 instant profile (CONTRACT-065) |
| R-11 | Field facets other than a range minimum are not checked | Check every core facet CONTRACT-081 enforces natively, so the evaluator refuses what the database would |
| R-12 | A step's `row.created` finds the created row among all rows, even if the person cannot see it | Keep: the person created it in this action |
| R-13 | An omitted optional input is skipped only when the value is exactly a `var` of it; `graph-write/2` tests "not included" and steps test "undefined" | One rule: not included in the call |
| R-14 | Message values: length is UTF-16 code units; the 32-value limit is not enforced by the engine | Count Unicode scalar values; enforce 32 in the evaluator |
| R-15 | `tx/2` has no batch of invocations in one transaction | Interpret batches until UMF has one |
| R-16 | Without strict mode, the database may show a person more than the app | Strict mode on every multi-person host; narrowing allowed for previews and single-person hosts |
| R-17 | Two internal errors escape as exceptions | Make both validation errors, unreachable at run time |
| R-18 | A snapshot reads every row of every record, with no bound | A per-record row bound in the host profile, refusing with a named code |
