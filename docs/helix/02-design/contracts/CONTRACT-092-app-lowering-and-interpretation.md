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
    - id: CONTRACT-065
      kind: references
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
    - id: CONTRACT-914
      kind: references
---

# CONTRACT-092: App lowering and interpretation functions for `umf.app`

**Package:** `umf.app` 0.2.0. **Status:** draft. Nothing in UMF implements it. The owner accepted the change list on 2026-12-30: D-1 to D-11 as SD-038 Q-1 ("Accept both lists"), and D-12 to D-16 as the answers to Q-2, Q-3 and the rest (SD-038 section 8).
The contract is accepted under ADR-011 when a `Fixtures:` line stands under every
normative rule and its evidence passes.

This contract defines what an app document means, as pure functions from data to data.
The functions are in the `umf-app` crate, outside `umf-core`, and reach each language
through the interfaces that [ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md) defines. Nothing here reads a
database, holds a transaction, keeps state between calls, reads a clock or calls back
into the host. The host reads and writes, in its own transaction, by running the
statements that Weft lowers from what these functions return.

The meaning was taken from the studio's JavaScript (`model.mjs`, `engine.mjs`,
`checks.mjs`, `semantics.mjs`) and its package text. Where this contract answers
differently, the item is in "Changes from the studio's runtime". Expressions are
[CONTRACT-091](CONTRACT-091-app-expression-language.md).

## Scope

In scope: `roles`, `identity`, `derived`, `access`, `foreignKeys`, `samples`, `checks`,
and the `umf.actions` actions of an app document bound to `graph-write` 1 or 2 recipes,
with their preconditions.

Kept and validated, with no meaning here: `name`, `description`, `useCase`, `version`,
`template`, `variantOf`, `owner`, `visibility`, `tags`, `fieldTypes`, `product`,
`backlog`, and `umf.ux`. `app.validate` keeps `umf.ux` as opaque content, checked for
shape only; its meaning is the studio's to validate (SD-038 sections 4 and 12).

Not interpreted by UMF in this version. `app.lower` reports each with
`APP_NOT_LOWERED`, and a host refuses a document that uses one, unless the construct's
behaviour is bound to a declared handler action ("Handler actions"). Each has a defined
place, whatever the host does meanwhile:

| Construct | Where it goes | What a host does meanwhile |
| --- | --- | --- |
| `actionSteps` and the `umf.app` handler profile | A handler action **[D-12]**: the behaviour is a registered handler, its reads and writes declared | Refuses the document |
| `dataSteps` | Steps that only read are read sets plus `app.derive`. Release data steps, one-off row changes when an app is republished, lower to set-based statements in the migration **[D-17]**; any other data step that writes is a handler action | Refuses the document, except that the host runs the lowered release data steps in its migration transaction |
| `notify` steps and `channels` | A fixed channel with a payload built from the parameters and the action's own effects lowers to an `emit` effect **[D-14]**. Computed recipients or conditions are handler `messages` on a declared channel | Refuses the document |
| Running one action over many parameter sets | Not a function of this contract **[D-15]**: the host calls the action once per set, each with its own key; atomic or resumable batches are CONTRACT-904's | The host loops, one call per set |
| `sources`, `schedules`, `umf.connect` handlers | Out of scope **[D-16]**: `umf.connect` stays with the studio (ADR-009 decision 1), and a later version may specify them with its own corpus | Refuses the document; the studio keeps its JavaScript for them |
| A host's `storage` and `directory` capabilities | Not app vocabulary. A handler receives neither in this version **[D-12]** | Refuses a document whose handler declares one |

## The functions

| Function | In | Out |
| --- | --- | --- |
| `app.validate` | A document | Diagnostics `{code, path, severity}` |
| `app.evaluate` | A rule, a scope, optional `data` (records with their rows, and relationships), optional clock | A value or an expression error (CONTRACT-091) |
| `app.lower` | A document | Row rules and refusal-coded constraints for `umf.tables`; one `tx/2` action per recipe action; for each handler action its declared reads, write frame, channels and failures; read sets for the records the app shows; and every construct not lowered, as `APP_NOT_LOWERED` with its path and reason |
| `app.bind` | A document, an action id, the identity, the parameters, fresh keys, the clock | The `tx/2` invocation inputs (for a handler action, the inputs the handler is called with), or a refusal decided without data (`FORBIDDEN`, `REQUIRED`, `INVALID`) |
| `app.admit_reads` | The lowered handler action and the declared read-set responses | Ok, or `HANDLER_READ_INCOMPLETE` when any response is partial ("Handler actions") |
| `app.admit_answer` | The lowered handler action, the bound inputs, and the handler's answer `{outcome, effects, messages}` | The answer's effects as a `tx/2` action document ready for `admit_action_tx2`, with its publications, or a refusal naming what the answer exceeded ("Handler actions") |
| `app.interpret` | A document, an action id, and the `tx/2` outcome or the core's classified native failure | The app outcome `{ok:true, created?, changed}` or `{ok:false, code, field?}` |
| `app.derive` | A document, the identity, a read-set response, the clock | The response's rows with their derived values. It builds the `data` of `app.evaluate` from the document (relationships from `foreignKeys`) and the response, so relationships are never defined by a caller outside `app.evaluate` |
| `app.samples` | A document | Seed rows, as data, for the database cases of `app.checks` |
| `app.checks` | A document | The document's checks as database cases in ADR-010's fixture format, each with its declared outcomes |
| `app.plan` | The old document (or none), the new document, and the ids of the release data steps the host's ledger already records as applied | The migration plan ("Release data steps and the migration plan") |
| `app.parse` | A rule | The typed tree with a path on each node, or the `EXPR_*` diagnostics (CONTRACT-091 "Parse, catalogue and serialiser") |
| `app.operators` | Nothing | The operator catalogue |
| `app.serialize` | A typed tree | The canonical rule JSON |
| `app.run_case` | One case of `app.checks`, the lowered document, the preview rows, and for each handler action step a caller-supplied answer | The per-step results and the rows after, labelled a preview report |
| `app.preview` | The output of `app.lower`, the preview rows, the identity, the clock, and a read set, a bound `tx/2` invocation, or a bound handler invocation with a caller-supplied answer | The read set's rows as that person, or the outcome, the preview rows after it, the `emit` publications and the aggregate results |

The host owns everything between these calls: reading, the transaction, running Weft's
statements in order, minting keys and passing them in, the clock, signing the identity,
and retries. Weft owns the SQL.

## The model

- **Rows** map each field's `name` to a CONTRACT-091 value of the field's type.
- **Key.** A record's key is its primary key, or its first key. A key of more than one
  field is refused (`APP_KEY_COMPOSITE`) **[change D-9]**. `$key` is the key's text.
- **Relationships** need a `foreignKeys` entry naming the source field that holds the
  target key, else `APP_FK_MISSING`.
- **Row order** is ascending key, typed, text by code point.

## Identity

`user` is built from the signed identity ([CONTRACT-087](CONTRACT-087-signed-identity.md)):
`user.key` is the signed subject, `user.roles` the in-app roles, `user.groups` the
groups. `user.row` is the row of the `identity` record whose key equals the subject,
when it is in the data; `user.name` and `user.email` are that row's `name` and `email`
fields, if it has them. Nothing else is merged into `user` **[change D-5]**.

## Scopes

| Context | Roots | Rows `rows` and `related` see | An expression error means |
| --- | --- | --- | --- |
| Derived value | `user`, `app`, `row` | The rows of the read-set response | The value is null |
| Access `when` | `user`, `row` | Lowered only; never evaluated by the interpreter | The rule is not lowered |
| Precondition | `user`, `params` | Lowered only, as the person | The rule is not lowered |
| Check `assert` and `bind` | `user`, `app` | The rows that person reads from the case's database | The check step fails |
| `app.evaluate` | As the caller gives | As the caller gives | Returned |

## Access

Visibility is decided only by row rules, which the database enforces. The interpreter
never filters rows for visibility on a host. The preview store applies the same
lowered rules to sample rows ("The preview store").

For each record, `app.lower` emits the select rule:

- No access rules: `allow` for the person audience. Without an identity, nothing is
  visible **[change D-1]**.
- Otherwise `any` over the record's rules. Each rule becomes `all` of `any` over
  `memberOfRole` for each of its roles, and its `when` lowered.

A `when` lowers when it is in CONTRACT-091's lowering subset after every derived value
it reads has been replaced by that value's expression:

| Form | Becomes |
| --- | --- |
| `row.f == user.key` | `owner` on `f` |
| Comparisons and booleans of row fields with literals | SD-035's `where` |
| `some(related(r), row.g == user.key)` and other existentials over relationships | `via` or `related` over the path, or SD-035's `memberIn` when the related record is declared a membership |

Anything else is `APP_NOT_LOWERED`. There is no mode in which interpreted visibility
narrows native rules.

## Actions

**Authorization.** `app.bind` refuses with `FORBIDDEN` when the action's
`authorization` is not `roles` or names no role of `user.roles`. `app.lower` also emits
row rules for each command the action uses, so that the database refuses the same
calls.

**Parameters.** `app.bind` checks, in declaration order:

- `REQUIRED` for a missing or empty required value parameter. A create's key is
  exempt, because the host passes a fresh key.
- `INVALID` for a value that does not fit its field. Types are checked as CONTRACT-081
  checks them natively, with RFC 3339 instants by CONTRACT-065 **[change D-7]**, and
  `allowedValues` and every facet CONTRACT-081 enforces.

Entity parameters become key inputs. A row the person cannot see is detected by the
database, below.

**Effects.** A `graph-write` recipe lowers in order to `tx/2` effects
([CONTRACT-911](CONTRACT-911-transactional-action-profile-v2.md)):

- `create` becomes `insert/1` ([CONTRACT-914](CONTRACT-914-action-insert-effect.md)),
  with the key from the host's fresh keys **[change D-10]**.
- `set` and `delete` become exact-key effects on the entity parameter's key, or on the
  key of a row created earlier in the same action. Each expects one row, so a row the
  person cannot see gives `expect_unmet`.
- `link` and `unlink` become an exact-key `set` of the foreign key field.
- A `notify` step with a fixed channel, whose payload is built from the parameters and
  the action's own effects, becomes an `emit` effect (CONTRACT-913) in order **[D-14]**.
  The host stages it in the transaction and delivers it after commit.
- Under `graph-write/2`, an assignment from an optional parameter that the call did
  not include is left out **[change D-8]**.

**Preconditions** lower in order, before every effect, to `assert`. Each `assert`
carries the precondition's failure code, and its `where` is the rule lowered under the
subset. A precondition is evaluated as the person, so it sees only visible rows
**[change D-3]**. A precondition that must see hidden rows, such as a unique name, is
written as a unique index or a check with that `refusal.code` (SD-035). The database then
enforces it, and the precondition is removed from the action. Anything else is
`APP_NOT_LOWERED`.

**Outcome.** `app.interpret` maps:

| From | To |
| --- | --- |
| Committed | `{ok:true, created, changed}`: `created` is the first inserted key, and `changed` lists `{record, key}` per effect, in order |
| `expect_unmet` on a precondition's `assert` | That precondition's failure code |
| `expect_unmet` on an entity's exact-key effect | `NOT_FOUND`, with `field` set to the parameter |
| The classifier's `PRECONDITION_FAILED` | The result's code, from the refusal table (SD-035) |
| The classifier's `CONFLICT` | The result's code: a refusal-coded unique constraint's code, else `CONFLICT` **[change D-6]** |
| The classifier's `DENIED` | `FORBIDDEN` |
| The classifier's `RETRY` | Not an app outcome. Retrying is the host's choice; if it does not retry, `app.interpret` refuses the input |
| The classifier's `NATIVE_FAILURE` | `NATIVE_FAILURE` |

The classifier's names are the shared ones. Their SQLSTATEs, codes,
messages and `retryable` flag are defined once, in ADR-010 decision 4
([ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md)). No app
outcome carries the native text.

**Team creation.** An action that creates a scope record, such as a team, also makes
its creator the first admin. No person rule can admit that admin row, because no admin
exists yet. The rule is SD-035's and ADR-010 decision 1's: team creation is a host
operation in one transaction the host owns, with two audiences. The team row is
inserted as the person and the creator's admin row under the batch audience. It is
not a `tx/2` action, because a `tx/2` action runs as one principal. `app.lower`
therefore lowers such an action to the person's `tx/2` action for the team row and
marks the membership `create` as `bootstrap`, for the host to write under the batch
audience in the same transaction. A `tx/2` effect never carries an audience of its
own.

## Handler actions

Some behaviour has no lowering: a precondition over an aggregate that the lowering
subset does not carry (a limit on the hours a person logs in a day is the standing
example), steps that branch, messages whose recipients are computed. Such an action is
bound to a handler under CONTRACT-900's `HandlerBinding`. It is the only place app code
runs, and it is narrow by construction: the host gives it declared data and checks what
it returns against declared writes, and the database still decides every row. There is
no all-rows engine, and nothing a handler returns is applied unchecked **[D-12]**.

This is the profile `umf.app.handler/1`. It is not CONTRACT-901's handler capability
(`read(frame,field)`, `create`, `set` and the rest, under a sandbox), and it claims none of
that contract's enforced-effects qualification for ambient access: Python cannot stop a
handler from opening a connection. What it claims is that the answer is held to its
declared frame by `app.admit_answer` and that the database's rules apply to every write.
A host that wants CONTRACT-901's stronger claim must qualify the handler under that
contract separately.

An app action declares `binding: {kind:"handler", profile:{id:"umf.app.handler",
version:"1"}, handler:{id, version}}` and, with its parameters, `authorization` and
`failures` as for a recipe action:

| Member | Meaning |
| --- | --- |
| `reads` | Ids of read sets (CONTRACT-090) of the document. The handler sees only these responses, served as the person. At most 16, and the read-set bounds apply |
| `writes` | The write frame: for each record the fields it may write, and the effect kinds it may use, from exact-key `insert`, `set`, `delete`; selector `set`, `delete` and `assert` (CONTRACT-912); and `maxEffects`, at most 256 |
| `channels` | The `emit` channels it may stage (CONTRACT-913) |

`app.lower` emits the handler identity, these declarations and the row rules for the
commands the frame names. It emits no effects, because the handler produces them per call.

**The host's sequence.** After the receipt decision (SD-911 section 3) has said
`execute`, inside the same `SERIALIZABLE` transaction:

1. The host runs each declared read set as the person (CONTRACT-090). `app.admit_reads` refuses
   `HANDLER_READ_INCOMPLETE` when any response carries `next` or `more:"omitted"`: it is
   partial, so the host does not call the handler,
   applies nothing, stores no receipt, and the caller gets `HANDLER_READ_INCOMPLETE`
   (not retryable until the data shrinks or the read set is widened). Otherwise the host
   passes the responses through `app.derive`, so the handler sees the values a page sees.
2. The host calls the registered handler with `{identity, params, reads, now, keys}`
   and nothing else. Its answer is `{outcome, effects, messages}`. `outcome` is
   `{ok:true}` or `{ok:false, code, field?}`.
3. `app.admit_answer` checks the answer. It refuses `HANDLER_UNDECLARED_RECORD`,
   `HANDLER_UNDECLARED_FIELD`, `HANDLER_UNDECLARED_EFFECT`, `HANDLER_UNDECLARED_CHANNEL`,
   `HANDLER_UNDECLARED_FAILURE` (an outcome code the action does not declare),
   `HANDLER_LIMIT` (more than `maxEffects`, counting messages, or over 1 MiB) and
   `HANDLER_ANSWER_INVALID`. A refusal applies nothing and gives the caller
   `HANDLER_FAILED`, with no handler text, and stores no receipt.
   Each answer `messages` entry becomes an `emit` effect (CONTRACT-913), appended in order
   after the answer's effects, so that emit ids and the receipt scope stay deterministic
   (SD-911 section 2.2). `app.admit_answer` checks each against the declared `channels`
   and CONTRACT-913's rules. `emit` needs a caller key, so a keyless call with messages is
   `HANDLER_ANSWER_INVALID`.
4. **A declared refusal.** An answer `{ok:false, code}` whose code the action declares,
   with no effects and no messages, is a business rejection. `app.admit_answer` returns
   it as `{rejected:{code, field?}}`, with no statements to run. The host rolls back to
   the savepoint and stores a rejection receipt, as for any `tx/2` rejection (SD-911
   section 2), so a replay of the same key returns the same refusal and never calls the
   handler. `interpret_tx2` expects status rows and an effect index; for this case it
   takes the pre-decided rejection `{code, effect_id:"handler"}` with no recipe index, an
   input SD-911 gains with track C's C1. `app.interpret` then yields
   `{ok:false, code, field?}`. An answer with `{ok:false}` that also carries effects is
   `HANDLER_ANSWER_INVALID`.
5. **An accepted answer** `{ok:true}`: the host admits the returned action document, with
   its effects and then its `emit` effects, using `admit_action_tx2`, runs Weft's
   statements for it, and goes on as for a recipe action: `interpret_tx2`, `app.interpret`,
   receipt, publications, commit. The database applies its row rules and `assert` effects
   to every write, as for any action. `app.interpret` takes `created` and `changed` from
   the effect results, as for a recipe; other members of the handler's `outcome` do not
   reach the caller.

`HANDLER_FAILED`, `HANDLER_UNAVAILABLE` and `HANDLER_READ_INCOMPLETE` store no receipt,
and the caller may send the same key again. `HANDLER_FAILED` and `HANDLER_UNAVAILABLE`
are retryable; a retry runs the handler again on fresh reads.

**Consistency.** The reads of step 1 and the writes of step 5 are in one
`SERIALIZABLE` transaction, so a concurrent change to what the handler read ends in
`RETRY`, and the host retries with fresh reads. Many calls at once against one limit
therefore cannot both pass it.

**Replay.** `decide_receipt_tx2` runs before the handler. A replay returns the stored
outcome and never calls the handler. The handler's id, version and build are part of
the binding (CONTRACT-901), so a receipt names the code that produced it.

**What the handler is not given.** A connection, a clock, randomness, rows outside its
declared reads, the host's `storage` or `directory`, or any other row-reading path.
Python has no permission model to enforce this: the handler is reviewed code the
operator installs and the host does not load from a document. What the host does
enforce is the answer, by `app.admit_answer`, and the database's rules on each write.
A handler that raises, or does not answer within the host's deadline, applies nothing:
the caller gets `HANDLER_FAILED`, or `HANDLER_UNAVAILABLE` for a deadline.
The deadline and the host's health signal are the host's (SD-038 section 10).

**Preview.** `app.preview` does not run handlers. A handler action in a preview is
`APP_NOT_LOWERED`.

## Many rows in one action

A recipe writes exact keys. "Submit a week and lock its entries" has two forms, and the
studio's authoring chooses by what the document needs **[D-15]**:

- **Lock by rule.** The entries' update rule carries a `where` over the parent's state,
  through `via`, so an entry is writable only while its week is open. Submitting is one
  exact-key `set` of the week, and the lock needs no write to the entries. This lowers
  today, subject to SD-035.
- **Selector effects.** When the entries must change too, a handler action returns a
  selector `set` with a `limit` (CONTRACT-912), inside its declared frame.

## Preconditions over aggregates

The lowering subset carries `count` of related rows compared with a literal, and no
`sum`. A precondition such as "the hours already logged that day plus these hours is at
most eight" therefore does not lower today. Two ways close it **[D-13]**:

- CONTRACT-912 gains an aggregate expectation on `assert`, and the subset gains `sum`
  and `count` over `rows` filtered by equality with parameters or row fields, compared
  with a bound. That is a change to CONTRACT-912, accepted by the owner (Q-3) to follow the handler
  path, and not made here.
- Until then the action is a handler action, as the owner decided (Q-3: "Yes, after handler actions work"). The handler reads the day's entries
  through a declared read set and returns either the writes or one of the action's
  declared failure codes. Consistency is the `SERIALIZABLE` transaction above.

## Release data steps and the migration plan

A release data step is a one-off row change that runs when an app is republished, for
example filling a new field from existing ones. The studio runs these in memory today,
over at most 10,000 rows. The owner decided on 2026-12-30 (item 506, "Allow them as
set-based SQL in the migration") that they are allowed in version 0.2.0 as set-based
SQL inside the migration **[D-17]**. This narrows D-11 for data steps only: D-11's text
stands for action steps, notify and batches, and D-12 to D-16 for the rest.

**What lowers.** A data step lowers to one set-based statement over one record's rows,
with no loop over rows and no pass in memory, in the host's migration transaction. It
targets SD-007's MIG-G02 closed UPDATE. MIG-G02 as written admits only one
parameter-free, non-batch UPDATE with one assignment, the predicate `isNull(target)`,
and `maxRows` of 1 to 10,000. D-17 keeps the wider lowering, a condition and several
assignments in one step, and that needs a named **SD-007 extension (conditions and
multiple assignments)**, a dependency of track E. Until it lands, only a step that
MIG-G02 admits as it is lowers: a null-fill of one target field by a row expression,
under the condition that the target is null. Every other step is refused by name
(`APP_DATASTEP_SHAPE`). This contract does not claim the closed UPDATE as it stands.

**Expressions.** A step's values and condition lower only when each form has an exact
equal in MIG-G02's `RowExpression`, for the same inputs:

| `umf.app.expr/2` | `RowExpression` | Condition |
| --- | --- | --- |
| `var` of a field of the row (a derived value is replaced by its expression first) | `field` | The field is an unchanged input of the target's table |
| A literal, including `null` | `literal` | Exact typed core literal |
| `coalesce` of 2 to 32 arguments | `coalesce` | No argument is text. `coalesce` here also skips `""`, which SQL `coalesce` does not, so a text argument is `APP_DATASTEP_NOT_LOWERED` |
| `cat` of 2 to 32 arguments | `concat` | Every argument is a text literal or a text field that cannot be null. `cat` here reads null as `""`, and prints numbers, dates and booleans as text; `concat` gives null for a null operand and has no casts. Otherwise refused |
| `+`, `*`, binary `-` | `add`, `multiply`, `subtract`; `+` and `*` of more than two arguments fold left | Exact numbers only; the static digit bound of SD-007 holds and the result has at most 38 significant digits (CONTRACT-091), else refused. Unary `-` is `subtract` of the literal 0 |
| `if` with condition and value pairs and an else | nested `conditional`, with `when` a `TableOperationPredicate` | The conditions are in CONTRACT-091's lowering subset over the same row's fields and literals. A condition that is null selects the next branch, as `conditional`'s unknown does |

The tree stays within depth 16 and 256 nodes, repeated references counted again. Any other
form has no exact equal and is `APP_DATASTEP_NOT_LOWERED`: `/`, `round`, `number`,
`duration-hours`, every date operator, `lower`, `trim`, `split`, `join`, `in` over text,
`present` on a text field, and every list operator that does not read other rows. Forms
that read other rows are `APP_DATASTEP_NOT_SET_BASED`.

**Equal results.** For every row, the statement gives the value `app.evaluate` gives for
the same expression on that row: three-valued null logic, the typed comparisons and
exact decimals of CONTRACT-091 (C-1 to C-14) agree with MIG-G02's null, type and
exactness rules. Where `app.evaluate` would give `EXPR_TYPE` or a value over 38 digits,
the plan refuses the step rather than lower it. A corpus case checks that equal inputs give
equal results (CONTRACT-093 `plan/datasteps-equivalence.json`).

**What is refused, by name.** `APP_DATASTEP_NOT_SET_BASED` for a step that reads other
rows (`rows`, `related`, `sum`, `count` over rows), needs an order between rows, or reads
another record. `APP_DATASTEP_NOT_LOWERED` for a form with no exact equal above, and for
`now`, `today` and any value that is not a function of the row and the document alone:
MIG-G02 forbids clock predicates and parameters, so a data step reads no clock.
`APP_DATASTEP_SHAPE` for a step that is not a null-fill of one target while the SD-007
extension has not landed. `APP_DATASTEP_BOUND` for a `maxRows` above 10,000.
`APP_DATASTEP_KEYS` for a step that inserts or deletes rows, because keys are the
host's (D-10). A document with a refused data step is refused whole, as with any
`APP_NOT_LOWERED` construct. Where rows must be created or removed, the behaviour is a
handler action or the host's own migration.

**The plan.** `app.plan` is a pure document diff. From the old document (or none, for a
first release), the new document and the ids the host records as already applied, it
returns:

- the added, changed and removed records, fields, relationships and constraints, as the
  intents of SD-007 (add, require, drop, change type) for the host's migration planner;
- the row-rule, read-set and `tx/2` action changes, as `app.lower` returns them for each
  document, with what each one adds, removes or changes;
- the release data steps in the new document whose ids are not applied, in order, each as
  a set-based statement description for Weft to compile, with a mandatory `maxRows` of
  1 to 10,000: the step's own declared bound, else 10,000, the ceiling the studio runs
  today;
- every refusal named above, and every change that loses meaning, explicitly (never a
  silent drop).

The plan reads no database and keeps nothing. Applying it is the host's: its migration
transaction, writer exclusion, the ledger of applied step ids, resumability and
recovery (SD-007; Batten's re-admission records). The host runs the statements Weft
compiles from the plan, checks each status row against `maxRows`, and records the ids it
applied. A step runs once per id.

## Derived values

`app.derive` computes each row's derived values in dependency order. A derived value
that reads another, through `row` or through rows it reaches, is computed after it. A
cycle is refused at validation (`APP_DERIVED_CYCLE`) **[change D-4]**. The rows seen are
only those of the read-set response, so a derived value summarises only rows the person
may see **[change D-2]**. An expression error gives null. Derived values are never
stored. The host calls `app.derive` on any read-set response before it shows it or hands it to a handler. A value that needs rows the person cannot see has no place in this version; a declared aggregate read for it is a later version.

## Samples and checks

`app.samples` gives each record's sample rows, converted by field type, with
relationship targets before their sources.

`app.checks` turns each check into one database case of the shared fixture format.
The case starts from the samples, loaded under the batch audience into an empty
database with the lowered schema and row rules, at the check's clock, else
`samples.clock`. It has one step per check step:

- `as` names the sample identity, signed as in "Identity".
- An `action` step is `app.bind`, then the lowered `tx/2` action run as that person,
  then `app.interpret`. Its declared outcome is the check's `outcome`: `ok`,
  `refused`, or a code.
- An `assert` step is `app.evaluate` over the rows that person reads; its declared
  outcome is that the rule holds.

The database harness of CONTRACT-093 runs the cases and compares each step with its
declared outcome. A check never touches live data.

## The preview store

The studio previews an app in WebAssembly, with no server (ADR-010 decision 4).
`app.preview` is that store, data in and data out: the caller passes the preview rows
in and gets them back changed. It keeps nothing between calls. It is meant to cover what
a host would do, so that an app builder sees the same outcomes; where it cannot, it says
so by name **[G2]**.

- **Rows.** It starts from `app.samples`. At most 10,000 rows in all; more is refused
  with `APP_PREVIEW_LIMIT`.
- **Reads.** A read set returns the rows that the record's lowered select rule admits
  for the identity, in the model's row order, with the same shape as a host's
  read-set response, so that `app.derive` takes either.
- **Writes.** A bound `tx/2` invocation applies its `assert`, exact-key, `insert/1` and
  selector effects (CONTRACT-912, with `limit`, `expect` and `on_limit`) in order, each
  checked against the lowered row rule for its command, and returns the `tx/2` outcome.
  A failed step leaves the rows unchanged. The only native failures it reports are
  `CONFLICT` on a duplicate key and `DENIED` on a rule that refuses; anything it cannot
  decide is `APP_NOT_LOWERED`.
- **Handler actions.** The caller runs its own sample handler, outside UMF, and passes
  only the answer `{outcome, effects, messages}`. `app.preview` produces the declared
  reads itself: it runs each declared read set over the preview rows as the person, so
  the responses are complete or marked partial as a host's would be, and a caller cannot
  supply a read that is partial or false. The caller gets those responses from the
  preview's read step, to give its handler. If the answer was computed from other
  reads, the preview cannot know; it checks only what it can, the answer's frame. Then it
  runs `app.admit_reads` and `app.admit_answer`, exactly as a host does ("Handler
  actions"), and previews the admitted effects as above. A refusal
  is the host's refusal, with the same `HANDLER_*` code. No handler code runs inside
  `app.preview`, and a handler action without an answer is `APP_NOT_LOWERED`.
- **Publications.** The result carries the `emit` publications of the invocation, in
  order, as `{channel, message_id, payload}`, with ids from `derive_emit_ids` (SD-911
  section 2.2). The preview's scope for it is fixed: tenant, store, principal, module and
  action are the constants `preview`, `preview`, the identity's key, the document's module
  id and the action id; the key is the bound invocation's key; `issued_at` is the clock
  the caller passes; and the recipe index is the effect's position. The ids are therefore
  deterministic and corpus-testable, and equal no host's. Nothing is delivered.
- **Aggregate preconditions.** `app.lower` reports a precondition over an aggregate as
  `APP_NOT_LOWERED` until CONTRACT-912 carries it (D-13, C4), and a host still refuses
  that document before then. In a recipe action the precondition stays in the document
  (CONTRACT-091 expression, declared failure code). The preview evaluates it with
  `app.evaluate` over rows the person reads, never over the whole store. The source
  differs by action: a recipe action declares no reads, so the preview reads the records
  its expression names, as the person, through the lowered select rules; a handler
  action uses its declared read sets, as its handler sees them. The result lists each as
  `{id, held, value, preview_only:true}`, and a failing one refuses with the action's
  declared failure code. It is a preview-only result, labelled so: it shows what the host
  would decide once the aggregate lowers or the action is a handler, and it never makes
  a host accept the document.
- **Team creation.** A `bootstrap` membership (see "Actions") is applied under the batch
  audience in the same step, as the host does.
- **Not a host's store.** No host serves from it, and no conformance result depends
  on it. The corpus may run its database cases through it as a report, never as a
  gate. Where it differs from PostgreSQL, PostgreSQL is right.

### The check runner

`app.run_case` is the one runner of a document's checks in the browser, so that the
studio does not write a second loop **[G1]**. It takes a case from `app.checks`, the
lowered document and the preview rows, and returns, for each step, whether its declared
outcome was met, the app outcome or the value, and the rows after the step. Each `action`
step is `app.bind`, `app.preview` and `app.interpret`; an `assert` step is `app.evaluate`
over what that person reads from the preview rows. A step on a handler action uses the
answer the caller supplied for it, else the step is reported `APP_NOT_LOWERED`. Its
comparison of the observed with the declared outcome is the shared one of ADR-010
decision 4. The result is labelled `{report:"preview"}`, never a gate. The PostgreSQL
harness of CONTRACT-093 runs the same cases and decides.

## Validation

The semantic validator runs after the package's JSON Schema. It keeps the studio's
diagnostic codes for the members in scope, and adds:

- `APP_DERIVED_CYCLE`;
- `APP_KEY_COMPOSITE`;
- `APP_NOT_LOWERED`, a warning from `app.validate` and an error from `app.lower`;
- `APP_PREVIEW_LIMIT`, from `app.preview`;
- `EXPR_TYPE`, wherever field types make it known.

## Errors and limits

Release data steps add `APP_DATASTEP_NOT_SET_BASED`, `APP_DATASTEP_NOT_LOWERED`, `APP_DATASTEP_SHAPE`, `APP_DATASTEP_BOUND` and `APP_DATASTEP_KEYS`. Handler actions add `HANDLER_FAILED`, `HANDLER_UNAVAILABLE`, `HANDLER_READ_INCOMPLETE` and the refusals of `app.admit_answer`. App refusal codes are `FORBIDDEN`, `NOT_FOUND`, `REQUIRED`, `INVALID`, the action's
declared failure codes, the codes of refusal-coded constraints, `CONFLICT` and
`NATIVE_FAILURE`. `RETRY` is a host retry, not an app refusal. The limits are CONTRACT-091's. The size of a read-set response is the
read-set contract's limit.

## Changes from the studio's runtime

| Id | The studio's JavaScript | This contract |
| --- | --- | --- |
| D-1 | A record with no access rules is visible to anyone, without an identity too; access `when` is evaluated in memory over all rows | Row rules only, enforced natively; no identity, no rows |
| D-2 | Derived values are computed over every row, so they can summarise rows the person cannot see | Over the person's read-set response only |
| D-3 | Preconditions see every row, so a refusal can reveal that a hidden row exists | As the person; hidden-row conditions become refusal-coded constraints |
| D-4 | Derived values take three passes in declaration and record order, and silently stop at depth three | Dependency order; cycles refused |
| D-5 | Identity attributes are merged into `user` and may replace `key` or `roles` | `user` is the signed identity and its identity row |
| D-6 | A duplicate key is `DUPLICATE_KEY` | The constraint's refusal code, else the classifier's `CONFLICT`; `RETRY` is retried by the host and never shown |
| D-7 | `timestamp` parameters are checked by the host's date parser; only a range minimum is checked | CONTRACT-065 and every facet that CONTRACT-081 enforces |
| D-8 | An omitted optional input is "not included" in recipes and "undefined" in steps | Not included |
| D-9 | Only the first field of a composite key is used | Refused |
| D-10 | Keys are minted from the time and a random number | Passed in by the host |
| D-11 | Action steps, data steps, notify and batches run in the engine | Not available in this version |
| D-12 | Any action's behaviour may be arbitrary code with access to every row | Code runs only in a declared handler action: declared reads served as the person, a declared write frame checked by `app.admit_answer`, the database's rules on every write |
| D-13 | Preconditions over aggregates are evaluated in memory over all rows | Lowered to an aggregate `assert` once CONTRACT-912 carries one; until then a handler action |
| D-14 | Notify steps run in the engine | A fixed-channel notify lowers to `emit` (CONTRACT-913); computed ones are handler messages |
| D-15 | A recipe or step may write any number of rows in the engine; batches run in it | Lock by rule, or a handler's bounded selector effects; batches are host loops over single calls |
| D-16 | `sources`, `schedules` and `umf.connect` handlers run in the studio's engine | Out of scope: refused by name, the studio keeps them |
| D-17 | Release data steps run in memory, over at most 10,000 rows | Allowed in v1 as set-based SQL in the migration (owner, 2026-12-30). `app.plan` lowers them to statements the host runs in its migration transaction. Narrows D-11 for data steps only; D-11's text stands for the rest |
