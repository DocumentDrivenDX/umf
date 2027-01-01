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

**Package:** `umf.app` 0.2.0. **Status:** draft. The `umf-app` crate implements `app.validate` (slice A4), `app.derive` (slice A6), `app.samples` and `app.checks` (slice B4), `app.preview` for reads (slice A11) and for writes (slice B5) and `app.lower` for access and read sets (slice A5); the other functions are not built. The owner accepted the change list on 2026-12-30: D-1 to D-11 as SD-038 Q-1 ("Accept both lists"), and D-12 to D-16 as the answers to Q-2, Q-3 and the rest (SD-038 section 8).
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
| `app.lower` | A document | Row rules and refusal-coded constraints for `umf.tables`; one `tx/2` action per recipe action; for each handler action its declared reads, write frame, channels and failures; read sets for the records the app shows; and every construct not lowered, as `APP_NOT_LOWERED` with its path and reason. Each read set comes with its `nodes` map for `app.derive` |
| `app.bind` | A document, an action id, the identity, the parameters, fresh keys, and the invocation's `issued_at` as its clock | The `tx/2` invocation inputs (for a handler action, the inputs the handler is called with), or a refusal decided without data: `FORBIDDEN`, `REQUIRED`, `INVALID`, and the failure codes the action declares for its input checks (D-20) |
| `app.admit_reads` | The lowered handler action and the declared read-set responses | Ok, or `HANDLER_READ_INCOMPLETE` when any response is partial ("Handler actions") |
| `app.admit_answer` | The lowered handler action, the bound inputs, and the handler's answer `{outcome, effects, messages}` | The answer's effects as a `tx/2` action document ready for `admit_action_tx2`, with its publications, or a refusal naming what the answer exceeded ("Handler actions") |
| `app.interpret` | A document, an action id, and the `tx/2` outcome or the core's classified native failure | The app outcome `{ok:true, created?, changed}` or `{ok:false, code, field?}` |
| `app.derive` | `{document, identity, response, nodes, clock?}`: the decoded read-set response and the record each of its nodes returns ("Derived values") | `{response, errors}`: the same response with each row's derived values added. It builds the `data` of `app.evaluate` from the document (relationships from `foreignKeys`) and the response, so relationships are never defined by a caller outside `app.evaluate` |
| `app.samples` | A document | Seed rows, as data, for the database cases of `app.checks` |
| `app.checks` | A document | The document's checks as database cases in ADR-010's fixture format, each with its declared outcomes |
| `app.plan` | The old document (or none), the new document, and the ids of the release data steps the host's ledger already records as applied | The migration plan ("Release data steps and the migration plan") |
| `app.parse` | A rule | The typed tree with a path on each node, or the `EXPR_*` diagnostics (CONTRACT-091 "Parse, catalogue and serialiser") |
| `app.operators` | Nothing | The operator catalogue |
| `app.serialize` | A typed tree | The canonical rule JSON |
| `app.run_case` | One case of `app.checks`, the lowered document, the preview rows, and for each handler action step a caller-supplied answer | The per-step results and the rows after, labelled a preview report |
| `app.preview` | The output of `app.lower`, the preview rows, the identity, the clock, and a read set, a bound `tx/2` invocation, or a bound handler invocation with a caller-supplied answer | The read set's rows as that person, with the read set's `nodes` map, or the outcome, the preview rows after it, the `emit` publications and the aggregate results |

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

- No access rules: no select rule is emitted, so the record is visible to nobody (deny
  by default). The owner answered on item 510 on 2026-12-31 "Visible to nobody (deny by
  default)". Without an identity, nothing is visible either **[change D-1]**.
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

### What `app.lower` returns for access (slice A5)

`app/lower` takes `{document}` and returns `{rules, readSets, notLowered}`:

- `rules` is one `{record, select}` per record whose access rules all lowered, in record id order. `select` is a `umf.tables` row rule:
  `any` over the record's rules, each `all` of `any` over `memberOfRole` for its roles and its `when` lowered, with a single member replacing its `any` or `all` and
  nested `all` or `any` flattened. A record with no access rules has no entry. A record with any rule that does not lower has no entry either; its
  rules are reported in `notLowered`, and a host refuses the document.
- A `when` lowers as: `row.f == user.key` (either side) to `owner` on `f`; a comparison, `in` with a literal list, `present`, and `and`, `or` and `not` of row fields and literals, to one `where`
  with `field`, `literal`, `eq`, `ne`, `lt`, `le`, `gt`, `ge`, `and`, `or`, `not`, `isNull` and `in`; `in(<literal>, user.roles)` to `memberOfRole` (D-22);
  `some(related(r), cond)` to `via` over the relationship (`forward` from its source, `inverse` from its target) with `cond` lowered on the other record; `count(related(r))` compared
  with a literal as at least one related row (`> 0`, `>= 1`, `!= 0`) to `via` with `allow`; a derived value replaced by its expression first.
  Everything else is `APP_NOT_LOWERED` with the reason: a count of no related rows, `not` of a role, owner or relationship test (`umf.tables` has no such negation), `user.key` anywhere but
  in equality with a field, `rows`, `filter`, `sum` and other operators, and a derived value used as an operand.
  Row rules of records that read each other through relationships in a cycle are also `APP_NOT_LOWERED`, for each access rule of the records in the cycle (CONTRACT-081).
- `readSets` has one entry per lowered record: `{id, nodes, declaration}`. The `id` and the node name are the record id made into a CONTRACT-090 node name (lower case, characters outside
  `[a-z0-9_]` replaced by `_`, prefixed `r_` when it does not start with a letter, at most 59 characters, a numeric suffix on a clash). `nodes` is `{<node>: {record}}`, which hosts pass to `app.derive`.
  `declaration` is `{id, parameters: [], nodes: [{name, page: 100, more: "cursor"}]}`: the CONTRACT-090 read set without the `read` declarations that an A2 read set binds,
  which `app.lower` does not emit until those reads exist.
- One predicate decides all of this. `app.lower`, and the `APP_STATE_DERIVED_READ` warning of `app.validate` for access rules and for preconditions, call the same function; a rule warns only
  when that function refuses it. For a precondition it is asked for the target `Precondition`, which accepts the forms of "Widened lowering for preconditions" and is not lowered by A5.
- Actions, handler reads, constraints, data steps and the other parts of the `app.lower` row are not built yet.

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

Entity parameters become key inputs, bound to their row; a row the person cannot see is
`NOT_FOUND`, from the leading asserts of "Widened lowering for preconditions" **[D-18]**.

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
enforces it, and the precondition is removed from the action. Entity fields, to-one
relationships, aggregates, input checks and role tests have their places in "Widened
lowering for preconditions" (D-18 to D-22). Anything else is `APP_NOT_LOWERED`.

**Outcome.** `app.interpret` maps:

| From | To |
| --- | --- |
| Committed | `{ok:true, created, changed}`: `created` is the first inserted key, and `changed` lists `{record, key}` per effect, in order |
| `expect_unmet` on a precondition's `assert` | That precondition's failure code |
| `expect_unmet` on an entity parameter's leading assert, or on the exact-key effect of a created row | `NOT_FOUND`, with `field` set to the parameter |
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
| `writes` | The write frame: for each record the fields it may write, and the effect kinds it may use, from exact-key `insert`, `set`, `delete`; selector `set`, `delete` and `assert` (CONTRACT-912), each with a `limit` within the executor's published ceiling; and `maxEffects`, at most 256 (effects, not rows) |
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

### The lowered action, `app.bind` and `app.interpret` (B3)

`app.lower` returns `actions`, one entry per recipe action that lowers whole: `{id, module, profile,
authorization, parameters, keys, inputChecks, clock, omit, failures, tx2}`. `tx2` is a `tx/2` action that the
core's `actions/tx2/admit` admits (CONTRACT-911): the leading entity asserts `found-<parameter>`, then the
precondition asserts `pre-<id>`, then the recipe's effects under their own ids. An action that does not lower
whole is reported `APP_NOT_LOWERED` at the path of what stopped it and is not emitted: a handler action, an
effect kind other than `create`, `set`, `delete`, `link` and `unlink`, a `policy` authorization, a
many-to-many association, an aggregate precondition (until C4), a precondition that reads two entity
parameters or a derived value, or a related field under `not`.

`app.bind` takes `{document, action, identity, params, keys, issued_at, store_now?}` and returns
`{ok:true, inputs, action, omitted}` or `{ok:false, code, field?, message}`. `inputs` holds each parameter
(an entity parameter is its key), the fresh `keys` the host passes, and `$user.key`. Numbers that fit 2^53 are
numbers; every other number travels as text until a decimal carrier exists. `action` is the `tx/2` action for
this call: under `graph-write/2` an assignment from an optional parameter the call left out is removed, and a
`set` left with no assignment is dropped (`omitted`); under `graph-write/1` the parameter is bound to null. The
refusals come in the order above. Facets enforced are type, `allowedValues`, `length`, `precision`, `scale` and
`integerWidth`. `store_now` is passed only for a fresh execution, after the replay decision; when the action
reads the clock, an `issued_at` more than 5 minutes from it is `INVALID` with `field: issued_at`.

`app.interpret` takes `{document, action, outcome, inputs?, omitted?}`, where `outcome` is the `outcome` of
`actions/tx2/interpret`, and returns the app outcome of the table above. A `retry` outcome is refused as
`INVALID`.

A host composes them in this order: `app.bind`, then `actions/tx2/admit`, `actions/tx2/bind` and `actions/tx2/interpret`
around its own transaction, then `app.interpret` on the outcome.

**Team creation's `bootstrap` mark is not built:** it waits for SD-035 memberships in the app's reach (slice A9).
It will derive from them: an action that inserts a row of a record a membership's `keys` point to gets the mark
`bootstrap: {record, values}` with the person field set to `$user.key`, the key fields set to the created key and
the literal equalities of the member table's batch insert rule. A missing or ambiguous rule is refused.

## Many rows in one action

A recipe writes exact keys. "Submit a week and lock its entries" has two forms, and the
studio's authoring chooses by what the document needs **[D-15]**:

- **Lock by rule.** The entries' update rule carries a `where` over the parent's state,
  through `via`, so an entry is writable only while its week is open. Submitting is one
  exact-key `set` of the week, and the lock needs no write to the entries. This lowers
  today, subject to SD-035.
- **Selector effects.** When the entries must change too, a handler action returns a
  selector `set` with a `limit` (CONTRACT-912), inside its declared frame.

## Widened lowering for preconditions

The owner answered on item 510 on 2026-12-31 "All widenings plus stored state (about 7
handlers)" to how far umf-app should go to shrink the handler path for workflow apps
like Timesheets. The widenings below are D-18 to D-23. Each keeps the decision in the
database or at bind time; none moves a decision into code.

**The order of refusals** for a call, for every action, is:

1. `app.bind`, without data: `FORBIDDEN`, then `REQUIRED` and `INVALID` in parameter order.
2. `app.bind`, without data: the input preconditions (D-20), in declaration order.
3. The leading entity asserts (D-18): `NOT_FOUND` with `field` set to the parameter, in
   parameter order.
4. The remaining preconditions as `assert`, in declaration order.
5. The effects.

A row the person cannot see is therefore `NOT_FOUND` before any precondition that reads
it can refuse, so no refusal reveals that a hidden row exists (D-3). This is the order
the change report asked for (its question 8); it changes which code a person sees first
when several would fail.

### Entity parameters and to-one relationships (D-18, D-21)

An action input that names a record by key is an entity parameter, and the call binds it
to that row. `app.lower` emits, first among the action's asserts, one exact-key `assert`
per entity parameter that expects exactly one row visible to the person; unmet is
`NOT_FOUND` **[D-18]**. A precondition then reads the row's stored fields as
`params.<x>.<field>`, and lowers to the `assert`'s `where` over that row, in the subset
as a field of the row. `present`, `in` over literals and comparisons with literals apply
to it as to any field.

`params.<x>.<rel>.<field>`, a stored field of the row's to-one relationship, lowers
through the foreign key field the relationship names (`foreignKeys`), to a lookup of the
related row by that key, at most two relationships deep **[D-21]**. The related row is
read as the person: a related row the person cannot see makes the condition unknown, so
the precondition's own failure code is the refusal (D-3). A to-many relationship, or a
derived value on the related row that reads other rows, is `APP_NOT_LOWERED`.

### Aggregate preconditions, widened (D-19)

CONTRACT-912's `assert` gains an aggregate expectation, as accepted in Q-3
("Yes, after handler actions work"): `{fn:"count"|"sum", field?, where, compare:{op,
bound}}` over one record, decided by the database in the invocation's transaction. D-13
named `sum` and `count` with equality filters. D-19 widens the forms that lower to it:

- `some(rows(r, f))` is `count(f) >= 1`, and `not(some(rows(r, f)))` is `count(f) = 0`;
  `all(rows(r, f), g)` is `count(f and not holds(g)) = 0`, where a `g` that is null does
  not hold (CONTRACT-091 "Null logic and truth");
- `and`, `or` and `not` inside the filter, with `!=`, `<`, `<=`, `>`, `>=` against
  literals, parameters, the row's fields or the bound;
- a bound or a filter value that is a function of the inputs, built from `start-of-week`,
  `start-of-month`, `month`, `add-days`, `date`, `+`, `-` and `*` over parameters and the
  invocation's `issued_at` (`today()` is its UTC date, taken as a bound input by
  `app.bind`; see "The clock of `app.bind`").
  The functions are those of CONTRACT-091 and are computed by `app.bind`, so the
  statement carries plain values;
- a role test (D-22) inside an `or` with an aggregate.

Not widened: a filter or bound that reads a cross-row derived value (D-23), `rows` nested
in a filter, a second record in one aggregate, and any text-to-date reading (CONTRACT-091
"Text against a date"). These stay `APP_NOT_LOWERED`, and the action is a handler action.
The aggregate is decided by the database, so a concurrent change ends in `RETRY` as for
any `SERIALIZABLE` statement.

Until CONTRACT-912 carries the aggregate (C4), `app.lower` reports each of these
preconditions as `APP_NOT_LOWERED`, a host refuses that document, and the action may be a
handler action meanwhile. The handler reads the rows through a declared read set whose
`input` binds (CONTRACT-090) take their values from the action's bound parameters, so it
reads one person's entries for one day, not every entry; consistency is the
`SERIALIZABLE` transaction.

### The clock of `app.bind`

The clock that `app.bind` receives is the invocation's `issued_at` (SD-911 section 2), not
the host's current time. A retry or a replay therefore recomputes identical values. The
values `app.bind` computes, such as clock-based bounds (`today()`, D-19) and the role
booleans (D-22), derive only from the caller's inputs, the signed identity and `issued_at`,
and are not added to the typed inputs that the binding digest covers: those inputs, the
principal in the receipt scope and `issued_at` already fix them. A replay returns the
stored outcome (`decide_receipt_tx2` runs first) whatever the clock is later.

`issued_at` is supplied by the caller, and CONTRACT-911 bounds it only by the future skew
and by retention. A caller could therefore backdate it to move `today()`, a
`start-of-week` bound or a "past" or "not in the future" check. For an action whose input
checks (D-20) or aggregate bounds (D-19) read the clock, the host refuses at execute with
`INVALID`, after `decide_receipt_tx2` so that a replay is unaffected, an `issued_at`
farther from the authoritative store clock than a clock-skew bound, in either direction.
The bound is tighter than retention. Its default is 5 minutes, and a host may configure
it. An action that reads no clock has no such bound beyond CONTRACT-911's.

### Input checks at bind time (D-20)

A precondition that reads only `params`, `user` and the clock, with no rows and no
entity field, is checked by `app.bind`, before any data is read, and refuses with the
action's declared failure code, not `INVALID` **[D-20]**. Like the role check (D-5,
"Authorization"), these checks bind only callers that go through `app.bind`. The database
does not enforce them, because they are not statements. A host must therefore never
invoke the lowered `tx/2` action directly. Quarter-hour, "is a Monday",
"not in the future" and a month format are examples. `app.lower` emits no `assert` for
them. Their order among themselves is declaration order, and they come before the entity
asserts (the order above).

### Role membership (D-22)

`in(<literal>, user.roles)` lowers, in an access rule to
`memberOfRole` (its `not` is `APP_NOT_LOWERED` there, because `umf.tables` has no negated role rule), and it and its `not` lower in a precondition to a boolean bind input that `app.bind` computes
from the signed identity's roles (D-5), so that it can sit in an `or` with an aggregate
inside one `assert`. This is a role test, never an input from the caller.

### Where it stays a handler action

Behaviour that writes many rows or computes the new state from other rows stays a handler
action (D-12, D-15), whatever lowers around it. Preconditions that read a cross-row
derived value are the next section's.

## State that actions store (D-23)

A modelling rule for apps whose preconditions or access rules depend on workflow state
**[D-23]**: state that a precondition or an access rule reads is stored in plain fields,
written by the actions that change it. A single-row write is a recipe effect. A write to
many rows is a handler action's selector effect (D-15, C5). Derived values are for
display. `app.lower` never lowers a precondition or access rule that reads a derived value
whose expression reads other rows (it is `APP_NOT_LOWERED`), and `app.validate` warns
before that, with `APP_STATE_DERIVED_READ`, naming the rule and the derived value and
pointing here.

**What changes in meaning when state is stored** (the change report's list, owner
decision of 2026-12-31 to include stored state):

- A stored flag, such as whether a decision still counts after a resubmission, is set by
  the actions in the order they ran. A derived rule compares values on every read. They
  agree when the actions run in order and differ for a tie in time, for rows written
  outside the actions (samples, imports, an administrator's correction) and for a later
  change to the value compared.
- A stored state, such as whether a request has been applied, changes only when an action
  writes it. A request stays open after the entry matches unless the action that changes
  the entry also closes the request, which is a many-row write and a handler.
- Two sources of truth: a derived value shown on a screen and the stored one that decides
  agree only if every write goes through the actions.
- A stored field is read from its own row, so it no longer depends on which other rows
  the person may read (D-3).

**Existing rows.** A stored field on rows already there is filled by a release data step
(D-17) where the step can express it from the same row. A step that must read other rows
is `APP_DATASTEP_NOT_SET_BASED`; then the host's own migration or a handler fills it, and
the migration plan says so (`app.plan` refusal).

**The bounds.** `maxEffects`, at most 256, counts effects: a selector effect is one effect
however many rows it touches. A selector effect's row ceiling is separate: its `limit`
(CONTRACT-912) is declared in the write frame within the executor's published ceiling.
Handler selector effects do not step: `app.admit_answer` refuses an answer over
`maxEffects`, or a selector effect whose matches exceed its `limit` (`on_limit` is
`reject`), with `HANDLER_LIMIT`, and nothing is applied. A write that would touch more
rows than that, such as locking every entry of a month, is a lock by rule (D-15): one
write of the month's lock row, with the entries' row rules refusing writes to a locked
month, so the lock needs no write to the entries and has no partial state.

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
stored.

`app/derive` takes `{document, identity, response, nodes, clock?}`. `identity` is `{key, roles?, groups?}` and builds `user` as in
"Identity"; `user.row`, `user.name` and `user.email` come from the row of the identity record whose key is `identity.key`,
when the response has it. `app` is `{name, version}` of the document.

`response` is the decoded read-set response of CONTRACT-090, as `readSets/decode` returns it:
`{readSet, consistency, data: {<node>: {items: [row], next?, more?}}}`, where a row holds its returned fields and, for each
child node, that child's `{items}` (or the row, or `null`, for a `one` or `optional` child). It is the only response shape: a host
passes what the decoder gave it, and `app.preview` returns the same shape. `nodes` names the record each node returns,
mirroring the read set's tree: `{<node>: {record: <record id>, children?: {<node>: ...}}}`. The crate flattens the tree by
`nodes`: the rows of one record from every node that returns it are one set, joined by key, and that set is what
`rows` and `related` see. `nodes` restates what the read set declares, so it is never written by hand: `app.lower` returns it with each lowered read set,
`app.preview` returns it with its read-set output, and a host passes that map to `app.derive` unchanged. If two nodes return the
same row of a record with different values for the same field, the call is refused with `APP_DERIVE_ROW_CONFLICT` at that field of
the later row, nodes in name order; the first value does not win. A node in the response that `nodes` does not name, a `nodes` entry naming no record, a
row without its record's key, a response without `data`, or an identity without a key is refused with `INVALID` at the pointer.

The result is `{response, errors}`. `response` is the input response with each row's derived values added under the derived
value's `name`, at every level, and every other member unchanged. `errors` holds one `{record, key, derived, code, path}`
for every derived value whose expression failed and so is null. A document with any validation error is refused with its
errors as `diagnostics`. A row carries only the fields its node returned, so a derived value that reads a field the node
left out sees it as missing.

The host calls `app.derive` on any read-set response before it shows it or hands it to a handler. A value that needs rows the person cannot see has no place in this version; a declared aggregate read for it is a later version.

## Samples and checks

`app.samples` takes `{document}` and returns `{clock?, identities, records}`. `identities` are the sample identities as
`{id, key, roles}` (`key` is the identity's own, else its `id`). `records` are `{record, rows}` with each row's values
converted by field type (`app.bind`'s rule: a number within 2^53 is a number, any other integer or decimal is text; a
date or timestamp must parse), and with relationship targets before their sources, else in declared order. A value
that does not fit its field, a field the record does not have or a record the document does not have is `INVALID` at
its pointer; a document with a validation error is refused with its errors.

`app.checks` takes `{document}` and returns `{cases, notLowered}`: one database case of the shared fixture format
(fixtures README, "Database case") for each check whose action steps all lower whole, and an `APP_NOT_LOWERED`
entry at the path of the step for each check that does not (a handler action has no lowered `tx/2` action to run).
A case is `{kind: "database", id, section, statements, expect}`. Its first statement is the plug point
`{action: {name: "app.load", clock, samples}}`: the host's provider loads the samples under the batch audience into
an empty database with the lowered schema and row rules, at the check's clock, else `samples.clock`. Each step
is one more statement, `{action: {name: "app.step", index, as, clock, ...}, observe: "step-<index>"}` with
`as` the signed person `{key, roles}`. An `action` step carries `action`, `params`, `bind` (rules the provider
evaluates as that person), `notified` and `declared`, the check's `outcome` (`ok`, `refused` or a code); the provider
runs `app.bind`, the lowered `tx/2` action as that person and `app.interpret`, and returns one row
`{result: "ok" | <code>}`, with `refused` for any failure when `declared` is `refused`. An `assert` step carries the
rule, which the provider evaluates with `app.evaluate` over the rows that person reads (`rows()`, `user`, `today`,
`now`), and returns `{result: true | false}`. `expect` is the final step's `result` and, for the earlier ones,
`steps`: the declared outcome of each, so the shared comparison decides each step.

The database harness of CONTRACT-093 runs the cases and compares each step with its declared outcome. A check never
touches live data.

## The preview store

The studio previews an app in WebAssembly, with no server (ADR-010 decision 4).
`app.preview` is that store, data in and data out: the caller passes the preview rows
in and gets them back changed. It keeps nothing between calls. It is meant to cover what
a host would do, so that an app builder sees the same outcomes; where it cannot, it says
so by name **[G2]**.

- **Rows.** It starts from `app.samples`. At most 10,000 rows in all; more is refused
  with `APP_PREVIEW_LIMIT`.
- **Reads.** `app/preview` takes `{document, lowered, identity, read, rows?, clock?}`: `lowered` is the output of `app.lower` for
  that document, `read` is the `id` of one of its read sets, and `rows` is `{records: {<record id>: {rows}}}`, else the document's
  `samples.records`. It returns `{response, nodes, errors}`. `response` is the decoded read-set response of CONTRACT-090
  (`{readSet, consistency: "snapshot", data: {<node>: {items}}}`) with the stored fields as given, no derived values and the rows of a node in key
  order; `nodes` is the read set's `nodes` map from `lowered`, which `app.derive` takes with the response. A node returns the rows of its record that the
  record's lowered `select` rule admits for the identity. A record with no `select` rule in `lowered` admits nothing (D-1). The preview evaluates
  the rule kinds of `umf.tables` over the whole preview rows: `allow` and `deny`; `memberOfRole`, true when the identity holds the role; `owner`, true
  when the field equals the identity's key; `any` and `all`; `where`, evaluated by `app.evaluate` on the row; and `via`, true when a row related by the
  foreign key of the relationship (forward or inverse) admits the inner rule. A rule that fails to evaluate hides the row and is listed in `errors` as `{record, key, code, path}`.
  A `read` naming no read set of `lowered`, a missing `lowered`, rows naming an unknown record, a row without its key or an identity without a key is `INVALID`
  at the pointer; two rows of one record with one key are `CONFLICT`; more than 10,000 rows is `APP_PREVIEW_LIMIT`; a document with a validation error is refused with its errors.
  A `via` counts a related row only when that row also passes its own record's `select` rule for the identity, as a database applies the joined table's row rule; a record with no `select` rule shows nothing (D-1). `app.lower` emits one relationship step per `via` and nests the rest, and the preview takes only `app.lower` output, so a `via` path of any other length is listed in `errors` as `APP_NOT_LOWERED`. `app.lower` refuses row rules whose records read each other through relationships in a cycle, as `APP_NOT_LOWERED` on each access rule of those records and with no rule or read set for them (CONTRACT-081 refuses cyclic policy dependencies regardless of rows); the preview keeps a row-revisit guard as a backstop, and a revisit hides the row and is listed in `errors` as `APP_NOT_LOWERED`. Paging (`next`, `more`), child nodes and handler reads are not served yet.
- **Writes.** `app/preview` takes `{document, lowered, identity, invoke, rows?, clock?}`, where `invoke` is the `ok`
  result of `app.bind` (`{inputs, action, omitted}`) for this identity; an invocation bound to another
  `$user.key`, an action the lowered document does not lower, or an effect that is not one of the lowered
  action's is `INVALID`. One invocation is applied at a time, and the store keeps nothing after it. It applies
  the lowered action's `assert`, `insert` (`on_conflict` reject) and exact-key `set` and `delete` effects in
  order, each over the rows the earlier ones left. A row counts only if the record's lowered `select` rule
  admits it for the identity, so an absent row and a hidden row are the same `NOT_FOUND`; a key that exists
  is a conflict whether or not the person can see it. Numeric fields compare as decimals (integers beyond 2^53
  and decimals arrive as text), text by code point; a pair that is not of one comparable type is
  `APP_NOT_LOWERED`, never false. The result is `{outcome, writeRules, rows, publications, errors}`:
  `outcome` is what `actions/tx2/interpret` returns for the status rows and the native failure the preview
  produced (`23505` for a duplicate key), `writeRules` is always `"not checked"`, `rows` is
  `{records: {<record>: {rows}}}` after the invocation (the rows as given when the outcome is not `committed`),
  and `publications` is empty. A committed preview does not prove that the database accepts the write: the
  rules of `insert`, `update` and `delete` are the tables extension's (SD-035), which the app document does not
  reach, and the preview neither lowers nor applies them, so it produces no `DENIED`. The preview takes no
  receipt: replay and conflict decisions are the host's (`actions/tx2/decideReceipt`), and it makes a keyless
  `interpret` call. It is `APP_NOT_LOWERED` for what it cannot decide: a selector effect, `on_limit` other than
  `reject`, and `on_unmet` other than `reject`. An `on_conflict` that differs from the lowered action's is
  `INVALID`, like any effect that is not the lowered action's.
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
  `python/umf_access/tests/test_app_lower_native.py` runs `app.lower` select rules and read sets on PostgreSQL 18 and
  compares each person's rows with this preview's, including a record with no rules and a joined record. Of the
  preview corpus's result cases, those not named here read through the statement Weft compiles. Three are
  refused by the deployment compiler, so no database holds their rules and the test pins the refusal, with the
  preview showing nothing: `via-row-of-a-record-without-a-select-rule-does-not-admit`,
  `row-rules-that-read-each-other-are-listed-and-hide-the-row` and `where-that-fails-hides-the-row-and-is-listed`.
  One falls back: `where-rule-admits-rows-by-field`. Weft 0.4.59 prepares no read for a table whose select rule has
  a `where` (it reports only "native table lifecycle payload or command meaning unsupported"), so that case reads
  with a plain `SELECT` under the deployed row policies. That checks the row rules, not the read-set statement,
  and only a literal `where` on a field; Weft compiles no `where` shape, so a lowered `where` rule has no read-set
  statement check yet (Orca item "Weft: prepare read-set reads for a table whose select rule has a where").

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

## The package

`umf.app` 0.2.0 is the package in `spec/extensions/app/` (`package.json`, `schema.json`). An app document carries it as
`vocabularies["umf.app"].version` (`"0.2.0"`) and `extensions["umf.app"]`. Records and relationships are the core module's
(`modules[].elements` of kind `record`, with `members` and `keys`; `modules[].relationships`), and actions are
`modules[].extensions["umf.actions"].actions`. A record is named in expressions by its element id: `rows("time_entry")`.
`app.validate` reads that shape; the schema holds the members and their inner shapes, and `app.validate` runs it.

**Differences from 0.1.0, for the studio's migration.** The inner shapes of 0.1.0 (`roles`, `identity`, `derived`, `access`,
`foreignKeys`, `fieldTypes`, `samples`, `checks`, `dataSteps`, `actionSteps`, `schedules`, `channels`, `sources`, `product`,
`backlog`) are unchanged except for these:

1. `vocabularies["umf.app"].version` is `"0.2.0"`. A document at `"0.1.0"` is checked for shape, with its rules read as
   `expr/2` for that check only, and gets `APP_VERSION`; any other version gets `APP_VERSION` and no further check.
2. Every rule, in `derived`, `access`, the checks' `assert` and `bind`, and the actions' preconditions, has `version: "2"`
   (0.1.0: `"1"`). The schema refuses `"1"`. The expressions themselves move to `umf.app.expr/2` (CONTRACT-091, C-1 to C-14).
3. A derived value's `scalarType` has no `float` (C-1). A `float` field is refused when an expression reads it
   (`EXPR_TYPE`), not at validation.
4. The meaning in the package text changes: a record with no access rules is visible to nobody (D-1), and a derived value is
   computed over the rows the person may see (D-2).
5. `umf.ux` and `umf.connect` are not part of the package and are not validated.

## Validation

`app.validate` runs the package's JSON Schema (`APP_SHAPE`, at the instance path), then the checks below, and returns
`{code, path, severity, message}` sorted by path, code and message. Paths are pointers into the document; for a rule they
reach into the expression (`.../expression/<pointer into the tree>`). The studio's codes for the members in scope are kept.
New codes:

| Code | Severity | When |
| --- | --- | --- |
| `APP_SHAPE` | error | The document has no `umf.app` extension, or the extension breaks the schema |
| `APP_VERSION` | error | The package version is not `0.2.0` |
| `APP_REF` | error | A reference names no record, field, relationship, sample identity or action of the document |
| `APP_ROLE_UNKNOWN` | error | A role (an access rule, a sample identity, an action's authorization) is not one of the app's roles |
| `APP_DUPLICATE_ID` | error | Two roles, derived values, access rules or checks share an id; or a derived value shares its name with another of its record or with a field |
| `APP_KEY_COMPOSITE` | error | A record's key has more than one field (D-9) |
| `APP_FK_MISSING` | error | A relationship has no `foreignKeys` entry |
| `APP_DERIVED_CYCLE` | error | A derived value reads itself, through `row` or through the rows it reaches (D-4) |
| `APP_PREVIEW_LIMIT` | error | `app.preview`: more than 10,000 preview rows |
| `APP_DERIVE_ROW_CONFLICT` | error | `app.derive`: two nodes return one row of a record with different values for a field |
| `APP_NOT_LOWERED` | warning | A source, schedule, channel or action steps entry, which UMF does not interpret; `app.lower` makes it an error |
| `APP_STATE_DERIVED_READ` | warning | A precondition or an access rule reads a derived value whose expression reads other rows, directly or through other derived values, and the rule does not lower once those derived values are replaced by their expressions (D-23) |
| `EXPR_*` | error | A rule's expression breaks CONTRACT-091: parse, arity, roots (`user`, `app`, `row` in a derived value; `user`, `row` in an access `when`; `user`, `params` in a precondition; `user`, `app` in a check) and the types the tree fixes |

- `APP_PREVIEW_LIMIT` is from `app.preview`. `EXPR_TYPE` from field types needs the evaluation's data and is `app.evaluate`'s.

## Errors and limits

`APP_STATE_DERIVED_READ` is a warning from `app.validate`. Release data steps add `APP_DATASTEP_NOT_SET_BASED`, `APP_DATASTEP_NOT_LOWERED`, `APP_DATASTEP_SHAPE`, `APP_DATASTEP_BOUND` and `APP_DATASTEP_KEYS`. Handler actions add `HANDLER_FAILED`, `HANDLER_UNAVAILABLE`, `HANDLER_READ_INCOMPLETE` and the refusals of `app.admit_answer`. App refusal codes are `FORBIDDEN`, `NOT_FOUND`, `REQUIRED`, `INVALID`, the action's
declared failure codes, the codes of refusal-coded constraints, `CONFLICT` and
`NATIVE_FAILURE`. `RETRY` is a host retry, not an app refusal. The limits are CONTRACT-091's. The size of a read-set response is the
read-set contract's limit.

## Changes from the studio's runtime

| Id | The studio's JavaScript | This contract |
| --- | --- | --- |
| D-1 | A record with no access rules is visible to anyone, without an identity too; access `when` is evaluated in memory over all rows | Row rules only, enforced natively. A record with no access rules is visible to nobody (owner, 2026-12-31); no identity, no rows |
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
| D-18 | An entity input is a key; preconditions look the row up with `some(rows(...), id == params.x and ...)` | The call binds an entity parameter to its row, `NOT_FOUND` comes from leading asserts before any precondition, and `params.<x>.<field>` reads that row (owner, 2026-12-31) |
| D-19 | Aggregate preconditions are evaluated in memory | The aggregate `assert` also accepts `some`, `not(some)`, `all`, `and`/`or`/`not` and `!=` or ordered comparisons in the filter, and bounds built from inputs and the date functions, database-decided (owner, 2026-12-31). Widens D-13 |
| D-20 | Conditions on the inputs alone are evaluated with the rows | Checked by `app.bind` before any data, with the action's declared failure code; they come before the entity asserts |
| D-21 | Relationships of the entity row are read through derived values | `params.<x>.<rel>.<field>` over a to-one relationship, at most two deep, read as the person |
| D-22 | `in("finance", user.roles)` is evaluated in memory | A role test: `memberOfRole` in access rules, a bind-computed boolean in preconditions |
| D-23 | Preconditions and access rules read derived values computed over other rows | Workflow state read by a precondition or an access rule is stored in plain fields written by the actions; `app.validate` warns `APP_STATE_DERIVED_READ` when such a rule reads a cross-row derived value and does not lower after inlining; derived values are for display |
