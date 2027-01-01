---
ddx:
  id: SD-038
  type: solution-design
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: ADR-006
      kind: informed_by
    - id: ADR-009
      kind: informed_by
    - id: CONTRACT-081
      kind: informed_by
    - id: CONTRACT-087
      kind: informed_by
    - id: CONTRACT-091
      kind: informed_by
    - id: CONTRACT-092
      kind: informed_by
    - id: CONTRACT-093
      kind: informed_by
    - id: CONTRACT-911
      kind: informed_by
---

# SD-038: Specifying and lowering the app vocabulary

**Status:** the owner accepted ADR-009 on 2026-12-30 (item 506), accepted the change lists and answered the questions of section 8 that day. Design only: no code, schema or fixture
is added. The decision is [ADR-009](../adr/ADR-009-app-vocabulary-in-umf.md). The rules
are [CONTRACT-091](../contracts/CONTRACT-091-app-expression-language.md) (expressions),
[CONTRACT-092](../contracts/CONTRACT-092-app-lowering-and-interpretation.md) (the
functions) and [CONTRACT-093](../contracts/CONTRACT-093-app-conformance-corpus.md)
(the corpus).

This design follows [ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md): one Rust core of pure functions, one
interface per language, the host doing all execution. It does not restate those rules.
It adds only what is specific to `umf.app`.

## 1. The terms

| Term | Meaning |
| --- | --- |
| The studio | The app builder that registers `umf.app`, `umf.ux` and `umf.connect` today and runs them in JavaScript |
| App document | A UMF document whose `umf.app` extension describes an app |
| Host | The server process that serves an app to people. It runs Python only and calls UMF through the Python interface |
| Lowering | Turning a construct into UMF's native forms (row rules, `tx/2` actions, read sets), so that the database decides |
| Interpreter | The `umf-app` crate: the pure functions of CONTRACT-092 |

## 2. The problem

An app document is declarative, but nobody has written down what it declares. Its only
definition is the studio's JavaScript, so a Python host cannot serve it, and nothing
can check that two readings agree.

**Evidence.** Read from the studio's repository at commit `704c79c` and from UMF `main`
at `460c8dbf`.

- **The meaning is code.** `expr.mjs` (310 lines), `engine.mjs` (590), `steps.mjs`
  (107), `model.mjs` (161), `checks.mjs` (118), `notify.mjs` (84), and the `umf.app`
  half of `semantics.mjs` (788 lines with `umf.ux`). The package files carry one
  paragraph of prose each.
- **The corpus is thin.** There is one example app (`timesheets.umf.json`, 284 KB).
  It has 85 derived values, 25 access rules, 27 actions and 7 checks with 54 steps.
  All 27 actions are `graph-write` recipes; there are no action steps or data steps.
  One studio test of 14 assertions covers the parsing operators.
- **The studio's two stores disagree.** In memory, rows come in insertion order. In
  PostgreSQL they come `ORDER BY` the key under the database's collation.
- **Answers depend on the host.** When the studio's `expr.mjs` is evaluated on its own:
  - `{"var": "row.constructor"}` returns a JavaScript function;
  - `now` reads the host clock when none is given;
  - `parse-date` falls back to the host's parser and time zone;
  - keys are minted from the time and a random number.
- **Answers look wrong.** Some examples:
  - `add-days` of null is `NaN-NaN-NaN`;
  - `null < 5` is true;
  - `"10" > "9"` is false;
  - NaN crosses JSON as null;
  - derived values stop after three passes with no diagnostic.
- **Visibility is computed after reading everything.** The engine reads every row,
  computes derived values over all of them, then filters. Its coercions also stop
  access rules from lowering to row rules: `"1.0" == 1` and `null < 5` have no
  equivalent in a SQL policy.
- **The studio asks for this move.** Its upstream proposal 6 asks UMF to own `umf.app`
  "with the studio as its first host and its test suite as the conformance tests".

## 3. The proposal

1. **UMF owns `umf.app`.** Its package and schema move to `spec/extensions/app/`, with
   the version raised to 0.2.0. `umf.ux` and `umf.connect` stay with the studio.
2. **One expression version, typed.** `umf.app.expr/2` keeps the studio's operators
   and replaces coercion with typed values and SQL null logic, so that its comparison
   and boolean subset means what CONTRACT-081's `Expr` means. UMF does not implement
   version 1. CONTRACT-091 lists each change (C-1 to C-14).
3. **The database decides; UMF lowers.** Access rules lower to row rules. Actions lower
   to `tx/2` actions: exact-key effects, `insert/1` and `assert`. The records a page
   shows lower to read sets. A construct that does not lower is refused by name
   (`APP_NOT_LOWERED`). There is no interpreted visibility and no strict mode.
4. **The interpreter is a pure crate.** `umf-app` holds the functions:
   `validate`, `evaluate`, `lower`, `bind`, `interpret`, `derive`, `samples` and
   `checks`. It sits outside `umf-core` and is shipped through the Python and
   TypeScript interfaces.
5. **A preview store, with no server.** The studio previews an app in WebAssembly,
   with no server, as the owner decided in ADR-010 decision 4. The `umf-app`
   WebAssembly package carries one in-memory store over sample rows, data in and data
   out: `app.preview` (CONTRACT-092, "The preview store"). It applies the same lowered
   row rules and `tx/2` actions to rows passed in, and returns rows. It is never a
   host's store, and no conformance result depends on it.
6. **Checks are database cases.** `app.checks` turns a document's checks into cases of
   ADR-010's fixture format, each with its declared outcomes. ADR-010's test-only
   database harness runs them (CONTRACT-093).
7. **Team creation is a host operation, with two audiences.** As SD-035 states, the
   team row is inserted as the person and the creator's admin row under the batch
   audience, in one transaction the host owns (ADR-010 decision 1). `app.lower` marks
   that insert `bootstrap` (CONTRACT-092, "Actions").
8. **Workflow state is stored, not derived.** State that a precondition or an access rule
   reads lives in plain fields written by the actions that change it; derived values are
   for display (CONTRACT-092 "State that actions store", D-23). A single-row write is a
   recipe effect, and a write to many rows is a handler's selector effect (D-15, C5).
   `app.validate` warns `APP_STATE_DERIVED_READ` when a rule reads a cross-row derived value.
   Existing rows are filled by a release data step (D-17) where it can express it from the
   same row, else by the host's own migration or a handler. A selector effect is bounded by
   `maxEffects`, at most 256; a write over a selector `limit` or `maxEffects` is `HANDLER_LIMIT`, not stepped, and a month lock is a lock by rule.
9. **Code, where an app needs it, has one narrow place.** An action that does not lower
   is bound to a registered handler under CONTRACT-900. The host gives it declared reads
   served as the person, `app.admit_answer` checks what it returns against a declared
   write frame, and the database applies its rules to every write (CONTRACT-092,
   "Handler actions"). There is no engine that receives every row and decides in code.

## 4. What is cut, and who owns it instead

| Cut from this design | Now |
| --- | --- |
| The snapshot over every row of every record | The host serves read sets as the person. `app.derive` computes derived values on the response |
| Interpreted visibility, and strict mode | Row rules only, enforced by the database |
| Interpreted actions returning keyed writes for the host to apply | `app.lower` returns `tx/2` actions. The host runs Weft's statements for them, the one write path |
| The key source inside UMF | The host mints keys and passes them to `app.bind` |
| The `umf.app` memory store, with its own visibility and write logic | `app.preview`: the lowered row rules and `tx/2` actions over sample rows, for preview only |
| Action steps, data steps, notify, batches of runs, `umf.connect` handlers | Not interpreted by UMF, except that release data steps lower to set-based migration statements (D-17). Each has a defined place: a declared handler action, an `emit` effect, a host loop, or out of scope (CONTRACT-092, "Not interpreted by UMF"). The studio keeps its JavaScript for `umf.connect` until a later version |
| Undo, history regions, audit and a draft's lasting rows | The studio's, in the browser: it diffs the rows it passed to `app.preview` against the rows it got back (G3). No `umf-app` change; the preview keeps nothing |
| `umf.ux` and `umf.connect` validation, the typed edit operations on a document, plain-words rendering, and the studio's own JavaScript lowering | `umf.ux` and `umf.connect` stay in the studio's JavaScript (G6, ADR-009 decision 1). The studio's lowering of actions retires when `app.lower` lands; the edit operations and plain-words rendering stay, and stop parsing once `app.parse` exists |
| Per-language adapters that compare for themselves, and differential runs between interfaces | The shared runner. Only the run against the studio's JavaScript remains, until that code is deleted |
| The NaN and missing-value tokens | Gone: version 2 has no NaN, and a missing value is null |
| Two versions of the language side by side | One version |
| The open-behaviour lists O-1 to O-17 and R-1 to R-18 | Answered as the change lists C-1 to C-14 and D-1 to D-11, which the owner accepted as one list on 2026-12-30 (section 8). D-12 to D-16 are this design's labels for the owner's answers to the handler, aggregate-assert and "accept the rest" questions |
| The rule, its deviations, the Go risks, and the Node addon and `tx/2` executor questions | The shared interface ADR |

## 5. The boundary with UMF actions and the host

| Construct | Lowered to | Owner of execution |
| --- | --- | --- |
| Access rules | `memberOfRole`, `owner`, `via`/`related`, and SD-035's `where` and `memberIn` | The database's row policies |
| Recipe effects | `tx/2` exact-key effects and `insert/1` | The host, running Weft's statement program |
| Preconditions | `tx/2` `assert` carrying the failure code; hidden-row conditions as SD-035 refusal-coded constraints | The host and the database |
| Page data | SD-037 read sets, one per record shown, each one statement | The host |
| Derived values | Not lowered: `app.derive` over the read-set response | UMF function, called by the host |
| Behaviour with no lowering (steps, aggregates, computed messages) | A declared handler action: declared reads, a declared write frame, `app.admit_answer` on the answer, the database's rules on every write (D-12) | A registered handler the host calls; the host runs the admitted effects |
| Notify with a fixed channel | `emit` effect (CONTRACT-913), D-14 | The host stages in the transaction and delivers after commit |
| Outcome | `app.interpret` over the `tx/2` outcome or the shared classifier's result (ADR-010 decision 4) | UMF function, called by the host; the host retries on `RETRY` |
| Checks | Database cases with declared outcomes | ADR-010's database harness: in CI on PostgreSQL 18, and the host's gate runs (ADR-010 decision 4) |
| Preview | `app.preview` over sample rows | UMF function, in the studio's WebAssembly package |

## 6. Alternatives rejected

| Alternative | Why not |
| --- | --- |
| A Python port of the JavaScript | Two readings of an unwritten vocabulary, forever |
| Keep the JavaScript's coercions as version 1 in Rust | They block lowering, and the installed base is one example app; the change report covers it |
| Interpret visibility and writes in UMF | Makes UMF an application runtime and a second write path |
| Compile everything, derived values included, to SQL | Derived values over related rows have no exact SQL form in this slice. They are computed on rows already read as the person |
| Fold the studio's steps into recipes now | No app in the corpus uses steps. A handler action carries them meanwhile |
| An all-rows Python engine in the host's process (Batten SD-050) | A third reading of the vocabulary, and the read model of section 2 that this design removes. Its needs are met by section 11 |

## 7. Compatibility and versioning

- Core document version 0.10.0 is unchanged.
- `umf.app` 0.2.0 and `umf.app.expr/2` are what UMF implements. The studio publishes
  0.1.0 and `/1` today, which UMF validates structurally and refuses to lower, naming
  the version.
- **Migration is the studio's.** The studio runs a migration that rewrites its
  documents to 0.2.0. Its reference adapter runs both versions on each document's
  samples and checks, and reports every value that differs, so that no meaning changes
  silently. The report has not been produced yet.
- The studio's diagnostic codes are kept. New codes are `EXPR_TYPE`,
  `APP_DERIVED_CYCLE`, `APP_KEY_COMPOSITE` and `APP_NOT_LOWERED`.
- `CHANGELOG.md` gets an `Unreleased` entry in each stage that ships code. This design
  adds none.

## 8. Questions for the owner: answered 2026-12-30

The owner answered these on item 506 on 2026-12-30. The answers are quoted as given.
Shared questions are in ADR-010.

**Q-1.** *Accept the expression fixes and behaviour changes (C-1..C-14, D-1..D-11) as
one list?* Answer: "Accept both lists". Accepted: the expression fixes C-1 to C-14
(CONTRACT-091) and the behaviour changes D-1 to D-11 (CONTRACT-092). The question was
written to be asked once the studio's change report on the example app exists (track A,
A7); it was answered before then, and the report still lists which screens and numbers
change.

1. **The expression fixes, C-1 to C-14 (CONTRACT-091).** Edge cases in formulas stop
   following JavaScript and follow plain rules: mixed text and numbers are an error
   instead of a guess, halves round as SQL does, decimals are exact, dates never fall
   back to the host's clock or time zone, and rows sort by key.
   *Cost:* a formula that relied on a JavaScript quirk gives a different answer or an
   error, and the report lists each one. `float` fields are refused until a later
   version.
2. **The behaviour changes, D-1 to D-11 (CONTRACT-092).** These are what a person
   sees: a record with no access rules is visible to nobody (D-1); totals and other
   derived values count only the rows the person may see (D-2); a refusal no longer
   reveals that a hidden row exists (D-3); composite keys are refused (D-9) and the
   host mints keys (D-10); action steps, data steps, notify and batches are not
   available in this version (D-11).
   *Cost:* apps add access rules where they had none. Dashboards that summarised other
   people's rows show smaller numbers; a declared batch read can be added later, only
   if an app needs it. Apps that use steps or computed notify move them into a handler action.

**Q-2.** *For app logic that cannot become database rules, add a narrow handler action
(declared reads, declared writes checked by the host)?* Answer: "Yes, handler actions".
Accepted, with D-12: the path is CONTRACT-092 "Handler actions", an action bound to a
registered handler under CONTRACT-900, with declared reads served as the person, a
declared write frame checked by `app.admit_answer`, and the database's rules on every
write. *Cost:* a registered, reviewed handler is code the operator installs, and Python
cannot confine it.

**Q-3.** *Should limits like a daily-hours sum become a database check (aggregate
assert)?* Answer: "Yes, after handler actions work". Accepted, with D-13: CONTRACT-912's
`assert` gains an aggregate expectation after the handler path works; until then such a
limit is a handler action. *Cost:* a change to CONTRACT-912 and a new Weft statement
form.

**Q-4.** *Until umf-app writes exist, how does a studio app run on batten?* Answer:
"Remove Node alone; studio stays on its vendored batten; no all-rows engine". Accepted:
section 10 records the sequence.

**Q-5 (the rest).** *Accept the rest as recommended: fixed notify as emit, computed via
handler; week lock as a row rule; sources, schedules, connect out of v1?* Answer:
"Accept all three". Accepted: D-14 (fixed notify lowers to `emit`, computed notify is
handler messages), D-15 (the week lock is a row rule, with handler selector effects when
entries must change, and batches are host loops) and D-16 (`sources`, `schedules` and
`umf.connect` handlers are out of version 0.2.0).

**Q-6 to Q-8 (app-builder scope).** The owner answered these on item 506 on 2026-12-30:

- *Publishing from the app builder.* Asked as: "it writes a release bundle and a request,
  and CI or an operator admits it; batten never deploys apps from inside an app?" Answer:
  "Yes: bundle plus request, admitted outside the app". Accepted: see section 12.
- *Release data steps in v1.* Answer: "Allow them as set-based SQL in the migration".
  Accepted as D-17: CONTRACT-092 "Release data steps and the migration plan". It narrows
  D-11 for data steps; D-11's text is unchanged.
- *Shared preview for invited testers.* Answer: "In-browser only; an operator may add a
  preview environment later". Accepted: see section 12.

**Q-9 and Q-10 (item 510, 2026-12-31).** The owner answered these after the studio's
Timesheets change report (studio PR 16, section 6 and section 10):

- *Q-9.* Asked as: "How far should umf-app go to shrink the handler path for workflow apps
  like Timesheets?" Answer: "All widenings plus stored state (about 7 handlers)". Accepted
  as D-18 to D-23 (CONTRACT-092 "Widened lowering for preconditions" and "State that
  actions store"): entity parameters (D-18), the wider aggregate `assert` (D-19), input
  checks at bind time (D-20), to-one relationships of entity parameters (D-21), role
  membership (D-22) and the stored-state modelling rule (D-23). Section 9 says where each
  lands. "About 7 handlers" is the report's expected count for Timesheets, not a result.
- *Q-10.* Asked as: "A record with no access rules: visible to nobody, or to everyone
  signed in?" Answer: "Visible to nobody (deny by default)". Accepted. This is what Q-1
  and D-1 said; CONTRACT-092 "Access" said `allow` for a record with no rules, and now
  agrees: a record with no access rules is visible to nobody.

Also a clarification, not a decision: under C-3 as accepted, comparing text with a date is
mixed types and an error (`EXPR_TYPE`); text becomes a date only through a date operator
(CONTRACT-091 "Text against a date").

Not decided here, from the same report's section 10: the folding of
`first(map(related(r), f)) == x` into an existential for to-one relationships (its question
6), and a case-insensitive refusal-coded unique constraint (its question 10). They stay open.

Decided elsewhere, not asked here:

- The slice order, read-only screen first: ADR-010, "Order of work", and its decided
  question 2.
- Who runs the database gates: the host's workers, with UMF's harness (ADR-010
  decision 4).
- A preview with no server, and its store: ADR-010 decision 4.
- The crate: ADR-010 decision 5. UMF owns `umf.app` and leaves `umf.ux` and
  `umf.connect` with the studio: ADR-009 decision 1.
- Hidden-row preconditions become SD-035 refusal-coded constraints (D-3), written by
  the studio's authoring agent with the precondition: the authors' choice.

## 9. The smallest studio slice, and sizes

The order is ADR-010's: first a read-only declared app screen, a page of the example
app served by a Python host as the signed person with its derived values; then writes.
The read-only screen runs on two lanes: SD-035 (the `where` rule first, then
memberships and refusal codes), and SD-037 read sets with the interpreter. The
dependencies' sizes are taken from their designs, as the cross-design review
re-estimated them. Read sets are SD-037's design, which reaches `main` with its own
pull request; this design references it and does not restate it.

**Track A, the read-only screen.**

| # | Work | Where | Size |
| --- | --- | --- | --- |
| A1 | The `where` row rule | SD-035 slice 1 | 1 week |
| A2 | Read sets, one statement per read set | SD-037 | 4 to 5 weeks |
| A3 | `umf-app`: `evaluate` and validation of `umf.app.expr/2` | This design | 2 weeks |
| A4 | `umf-app`: the package, `validate`, with the `APP_STATE_DERIVED_READ` warning (D-23) | This design | 1.5 weeks |
| A5 | `umf-app`: `lower` for access and read sets, with deny by default for a record with no rules (D-1) and role tests in access rules (D-22) | This design, after A1 and A2 | 1.5 weeks |
| A6 | `umf-app`: `derive` | This design | 1 week |
| A7 | The corpus for A3 to A6, and the studio's reference adapter and change report | This design, UMF and the studio | 1.5 weeks |
| A8 | A3 to A6 through the Python and TypeScript interfaces | This design | 0.5 to 1 week |
| A9 | Memberships and `memberIn`, fresh installs | SD-035 slice 2 | 2 to 3 weeks |
| A10 | Refusal codes, mapped to ADR-010's classifier | SD-035 | 1 to 1.5 weeks |
| A11 | `app.preview` for reads: sample rows, the lowered select rules, read sets | This design | 2 weeks |

A5 built the lowering subset as one predicate in one code path: `app.lower` and the `APP_STATE_DERIVED_READ` warning call it, and the second copy that A4 kept in `document.rs` is gone. A5 also replaced the temporary reads of A11: `app.preview` now takes the output of `app.lower` and a read set id, and the read sets and node names come from `app.lower`.

A8 exposes `app.evaluate`, `app.validate`, `app.derive`, `app.preview` and `app.lower` as five functions in each of two interfaces, and neither holds app logic. Python: `umf.app`. TypeScript: `createAppEngine` in the Node package and in the WebAssembly package, both built from one operations module (`bindings/core/node/src/app.js`, copied to the WebAssembly package by `wasm-package-sources.ts`). Each call makes one `app/<operation>` request to the wire dispatcher that runs the one `umf-app` crate, so a fixture under `fixtures/app/` passes through every interface by the same path; the Go interface already reaches the same dispatcher (ADR-010).

- **Calendar:** about 6 to 8 weeks. The SD-035 lane is A1, A9 and A10, 4 to 5.5 weeks.
  The other lane is A2 beside A3, A4, A6, A7 and A11, then A5 and A8.
- **Effort:** 8 to 10.5 weeks of dependencies and 10 to 10.5 weeks of this design.

**Track B, writes and checks.** It follows track A.

| # | Work | Where | Size |
| --- | --- | --- | --- |
| B1 | `tx/2` as pure functions, with exact-key effects, `insert/1` and `assert` | SD-911, cut to that subset | 2 to 2.5 weeks |
| B2 | Weft's statement program for those effects | Weft | 1 to 1.5 weeks |
| B3 | `umf-app`: `lower` for actions, `bind`, `interpret`, and team creation's `bootstrap` mark; with the widenings that need no new database form: entity parameters and their leading asserts (D-18), to-one relationships (D-21), input checks at bind time (D-20), role tests in preconditions (D-22), and the order of refusals | This design, after B1 | 2.5 to 3 weeks |
| B4 | `umf-app`: `samples`, `checks`, and their database cases in ADR-010's harness, in CI on PostgreSQL 18 | This design | 1.5 weeks |
| B5 | `app.preview` for writes: exact-key effects, `insert/1` and `assert`, one invocation at a time | This design | 1.5 to 2 weeks |
| B6 | The database gates (CONTRACT-093, ADR-010 decision 4) | The host's workers | 1 week |
| B7 | The studio uses the TypeScript interface for preview and authoring of these members | The studio | 1.5 weeks |

B4 is built as `app.samples` and `app.checks` (CONTRACT-092 "Samples and checks"), with `fixtures/app/samples` and `fixtures/app/checks`, and their database cases run through the ADR-010 harness in the `python-app-lower-native` job on PostgreSQL 18 (`python/umf_access/tests/test_app_checks_native.py`). Assert steps run against the database now. Action steps that bind are expected failures until B2 (Weft's statement program for `tx/2`) lands.

B1 is built as the operations of CONTRACT-911 "Decision functions": `actions/tx2/admit`, `bind`, `checkHorizon`, `decideReceipt` and `interpret`, for exact-key effects, `insert/1` and `assert`, with their corpus under `fixtures/actions-tx/functions/`. The emit ids of SD-911 section 2.2 wait for `emit`, which is outside the subset.

B3 is built as `app.lower` for actions (CONTRACT-092 "The lowered action, `app.bind` and `app.interpret`"), `app.bind` and `app.interpret`, with D-18, D-20, D-21 and D-22 (as input checks) and the order of refusals; its corpus is `fixtures/app/lower/actions.cases.json`, `fixtures/app/bind` and `fixtures/app/interpret`. The `bootstrap` mark waits for SD-035 memberships (A9) and derives from them, and the aggregate precondition (D-19) waits for C4.

B5 is built as the write half of `app.preview` (CONTRACT-092 "The preview store", Writes): one bound `tx/2` invocation over the preview rows, with `assert`, `insert` and exact-key `set` and `delete`; its corpus is `fixtures/app/preview/writes.cases.json`. It runs in the browser or any interface, never on a host. It does not check the write rules (every result says `writeRules: "not checked"`, and a committed preview is not proof of acceptance) and produces no `DENIED`, because the app document carries only `select` rules, and no publications until `emit` is in the subset.

- **Effort:** 3 to 4 weeks of dependencies, 5.5 to 6.5 weeks of this design, 1 week
  of the host's and 1.5 weeks of the studio's.

**Track C, the handler path.** It follows track B, and it is needed only by documents
that use it.

| # | Work | Where | Size |
| --- | --- | --- | --- |
| C1 | `app.lower` for handler declarations, `app.admit_reads` and `app.admit_answer` | This design, after B1, SD-911's pre-decided rejection input for `interpret_tx2`, and C5 for selector effects in a handler's frame (dependencies) | 1.5 to 2 weeks |
| C2 | The corpus for C1 (`admit/`, `lower/handlers.json`) | This design | 0.5 week |
| C3 | The host: handler registry, the deadline, the host acceptance cases of CONTRACT-093 | The host's workers | 1.5 to 2 weeks |
| C5 | Selector effects as functions: `set` and `delete` with `where` and `limit` (CONTRACT-912, no stepping in handlers), which B1 cuts from the first subset, and Weft's statements for them | SD-911 section 2.1 ("the rest follow") and Weft, after B1; sized in SD-911 | Not sized here |
| C4 | The aggregate `assert` in CONTRACT-912, widened as D-19 (`some`, `not(some)`, `all`, `or`, `!=`, bounds from inputs and the date functions), its Weft statement, and `app.lower` for it (Q-3, after C1 to C3) | SD-911 and Weft; the lowering in this design, 0.5 week | 3 to 4.5 weeks |

- **Effort:** 2.5 to 3 weeks of this design (C1, C2 and C4's lowering), 1.5 to 2 weeks of the host's (C3) and
  3 to 4.5 weeks of dependencies (C4). Tracks A, B and C together are 18 to 20 weeks of this
  design.

**Track D, the studio's browser surface.** It serves the app builder, which runs most
authoring logic in the browser with no all-rows engine anywhere. D1 may start with track A;
D2 follows C1 and C5, and D3 follows D2.

| # | Work | Where | Size |
| --- | --- | --- | --- |
| D1 | `app.parse`, `app.operators` and `app.serialize`, with their corpus (G5) | This design, after A3 | 1 to 1.5 weeks |
| D2 | `app.preview` for handler answers, publications, selector effects, aggregate results and `bootstrap` (G2) | This design, after C1, C5 and B5 | 1 to 1.5 weeks |
| D3 | `app.run_case` and its corpus (G1), handler-step cases included | This design, after D2 and B4 | 0.5 to 1 week |
| D4 | The package budget of section 12 and its benchmark (G4) | This design, with A8 | 0.5 to 1 week |

- **Effort:** 3 to 5 weeks of this design. Tracks A to D together are about 21 to 25
  weeks of this design.

**Track E, release data steps and the migration plan (D-17).** It follows the lowering
of track A and needs SD-007's MIG-G02 closed UPDATE and Weft's statement program for it.
MIG-G02 admits one parameter-free UPDATE with one assignment under `isNull(target)`; D-17's
wider lowering (a condition, several assignments) needs an **SD-007 extension**, which is
that design's work and not sized here. Until it lands, only a null-fill of one target lowers
and every other data step is refused by name (`APP_DATASTEP_SHAPE`).

| # | Work | Where | Size |
| --- | --- | --- | --- |
| E0 | The SD-007 extension (conditions, multiple assignments) and Weft's statements for it | SD-007 and Weft | Not sized here |
| E2 | Data steps lowered to set-based statement descriptions with a mandatory `maxRows`, the expression mapping and the refusals | This design, after A3 and A5, and SD-007 MIG-G02 (E0 for the wider shapes) | 1 to 1.5 weeks |
| E1 | `app.plan`: the pure diff of two documents into intents, lowering changes, the data steps from E2 and refusals | This design, after E2, B3, A4 and A5 | 1.5 to 2 weeks |
| E3 | The corpus (`plan/`) | This design | 0.5 week |
| E4 | The host: run the plan in its migration transaction, the ledger of applied step ids, `maxRows` checks | The host's workers, on Batten's re-admission records and SD-007 | Not sized here |

- **Effort:** 3 to 4 weeks of this design. Tracks A to E together are about 24 to 29 weeks
  of this design.

**Sized in ADR-010, not here.** The one dispatch to the wheel and the WebAssembly
package, the comparison function and each generic loop: about two weeks, before any
fixture runs.

Steps, notify and data steps are not interpreted in this version, except release data steps (D-17, track E); track C is the narrow path for the rest, and their own language is not sized. All sizes are
estimates from reading.

**What starts now.** With Q-1 answered, track A's A3 to A8 and A11 and track B may be
built, under the draft contracts; A1, A2, A9 and A10 are their own designs' work. Track
C follows B, and C4 follows C1 to C3 (Q-3). The contracts become accepted under ADR-011: a `Fixtures:` line under every normative
rule, the gates of B6 as evidence (ADR-010 decision 4), and the owner's approval.
`umf.app` 0.2.0 becomes selectable only after those gates pass.

## 10. How a Batten host runs a `umf.app` document

Batten's host serves the document with Python and the database. It calls UMF's pure
functions through the Python interface, which is the native wheel of ADR-010 decision 2:
one generic call, a JSON request in and a JSON result out, by operation name. No Node
starts, and no UMF function reads a database or keeps state.

**A page.**

1. The host establishes the signed identity (CONTRACT-087).
2. It runs the page's read sets (CONTRACT-090) as that person. The database's row rules
   decide which rows come back.
3. It calls `app.derive` on the response, with the identity and the clock, and returns
   the rows with their derived values.

**A recipe action.**

1. `app.bind` checks the role and the parameters, with fresh keys and the clock the host
   passes in.
2. The host begins a `SERIALIZABLE` transaction, calls `bind_invocation_tx2`,
   `check_horizon` and `decide_receipt_tx2`, and on a replay returns the stored outcome.
3. On `execute` it runs Weft's statements in order. The database enforces the row rules,
   the `assert` preconditions and every constraint.
4. `interpret_tx2` and `app.interpret` give the outcome. The host writes the receipt,
   stages the `emit` publications, commits, and retries on `RETRY`.

**A handler action** adds, between 2 and 3, the sequence of CONTRACT-092 "Handler
actions": the declared read sets, `app.derive`, the registered handler, then
`app.admit_answer`.

**What stays with the host.** The connection and the transaction, the receipt store, the
clock and the keys, the outbox and its delivery, retries, and the handler registry. For
a hung handler the host owns the defence: a deadline per call, the idle-in-transaction
timeout of its transaction so that no write lock is held, a log line naming the action,
and a health signal after a number of overdue calls. Only handler actions can hang. A
recipe action and a page are pure functions and a statement, bounded by CONTRACT-091's
limits, so the exposure is far smaller than a host in which every call runs code.

**The Timesheets mapping.** Counts are from section 2. Which rules take the second
column's alternative is not known until A7 (section 13).

| Construct | Mechanism | Who decides |
| --- | --- | --- |
| `roles`, `identity` | `user` from the signed identity; `app.bind` role check; `memberOfRole` rules | UMF function, database |
| Access rules (25) | Row rules from `app.lower`; otherwise `APP_NOT_LOWERED` | Database |
| Derived values (85) | `app.derive` on the read-set response | UMF function |
| Page data | Read sets, one per record shown | Host runs, database filters |
| Actions (27, all `graph-write`) | `tx/2` actions: `insert/1`, exact-key effects | Host runs Weft's statements, database |
| Preconditions | `assert` before the effects, with the failure code | Database |
| A limit over a sum, such as hours a day, and other aggregate preconditions | The aggregate `assert` (D-13, widened by D-19); until C4, a handler action | Database, or handler plus `SERIALIZABLE` |
| A condition on a looked-up record | An entity parameter and `params.<x>.<field>` (D-18, D-21) | Database |
| A condition on the inputs alone | `app.bind`, before any data (D-20) | UMF function |
| Submit a week and lock its entries | Lock by rule, with one exact-key `set` on the week; else a handler's selector `set` (D-15) | Database, or handler |
| Team creation and its first admin | Person's `tx/2` action and a `bootstrap` membership the host writes under the batch audience | Host, one transaction |
| Messages | `emit` effects (D-14), or handler `messages` | Host stages, after commit delivers |
| Checks (7, 54 steps) | `app.checks` as database cases | Harness |
| Steps, `umf.connect`, schedules | None in this version | Refused, or a handler action (steps) |

Nothing in the table needs the host to read every row of a record and decide in code.

**Expected Timesheets result (not a measurement).** The change report (studio PR 16)
counted 16 of 27 actions as handler actions on the contracts as accepted at 30 Dec
2026. With the widenings D-18 to D-22 and the stored-state rule D-23, the report's
reading is that about 7 stay handlers: `log-time`, `submit-week`, `resubmit-week`,
`approve-project`, `return-project`, `lock-month` and `withdraw-week`. Each writes many
rows or computes the new state from other rows. If a month lock is a lock by rule (D-15)
and `locked` stays derived, `lock-month` becomes a recipe. The remaining actions are
recipes. This is the report's reading of the formulas; no lowering has run.

**Between the Node worker's removal and track B (Q-4).** Nothing in this design serves a
studio document before track B. The owner's answer is option 1 ("Remove Node alone;
studio stays on its vendored batten; no all-rows engine"). The options were:

1. *Remove the Node worker now, hold the studio on the Batten commit it vendors until
   its document runs on the functions of this design, and add no all-rows engine.*
2. *Ship an all-rows Python engine as a stopgap, to be replaced by the functions.* It
   builds a third reading of the vocabulary and a read model that CONTRACT-090 rejects.
3. *Keep the Node worker until track B.*

Option 1 is decided. The removal stands on SD-037 without an engine, and it is its own
change.

## 11. What Batten's SD-050 asked for, and where it goes

Batten's SD-050 (pull request 368, proposed) puts a Python `AppEngine` in the host's
process, which decides each call over every row. This table lists what it asks or
guarantees, so that nothing is dropped. "Closed" means this record adds the place.

| # | SD-050 asks or guarantees | Where it goes | Status |
| --- | --- | --- | --- |
| 1 | No part of Batten starts Node | ADR-010 decision 2 (native wheel); section 10 | Covered, when built |
| 2 | The engine decides, the host acts; values in, answer out | ADR-010 decision 1; pure functions; handler path for code | Covered |
| 3 | One transaction for the decision, every change and the receipt | CONTRACT-911; SD-911 section 3; section 10 | Covered |
| 4 | A daily-hours limit that concurrent calls cannot both pass | D-13 aggregate `assert`, or a handler under `SERIALIZABLE` (CONTRACT-092); host case in CONTRACT-093 | Closed |
| 5 | Submit a week and lock its entries, never half way | One transaction; lock by rule or selector effects (D-15) | Closed |
| 6 | No path to a table except through the action's rules | Row rules for each command the action uses; SD-035 default deny | Covered, not verified |
| 7 | Derived values | `app.derive` on read-set responses (D-2) | Covered |
| 8 | Access rules | Row rules; `app.bind` role check | Covered |
| 9 | Steps | A handler action (D-12) | Closed |
| 10 | Checks | `app.checks`, the harness | Covered |
| 11 | Staged messages in the transaction | `emit` effects (CONTRACT-913), or handler messages | Closed |
| 12 | Receipts, replay, a caller key, `issued_at` | `bind_invocation_tx2`, `check_horizon`, `decide_receipt_tx2` | Covered |
| 13 | The host checks the answer against declared records, fields and channels | `app.admit_answer`; Weft admission; the database | Closed, and wider: frames, effect kinds, limits |
| 14 | Effect and message limits (256) and a bounded answer | `maxEffects` at most 256, 1 MiB answer (D-12) | Closed |
| 15 | Rows read: all, at most 1,000 a table and 4 MiB | Declared read sets, at most 10,000 rows and 8 MiB (CONTRACT-090) | Replaced |
| 16 | A failing engine tells the caller nothing; the host logs | `HANDLER_FAILED`, no handler text | Closed |
| 17 | A hung call does not hold the write lock; a health signal | The host's deadline and idle timeout; only handler actions can hang (section 10) | Closed, host-owned |
| 18 | The operator installs the engine; a release carries no code; a host refuses a prepared app without it | A `HandlerBinding` is an inert identity (CONTRACT-900); the host refuses a handler action without a registered handler | Closed |
| 19 | Which engine served which receipt | Handler id, version and build in the binding (CONTRACT-901) | Closed |
| 20 | One release format that names no runtime | A `umf.app` document and the prepared store; Batten's format decision | Host-owned |
| 21 | Local host and Databricks host share one path | The same functions; gates on PostgreSQL 18 and the managed service (ADR-010 decision 4) | Covered |
| 22 | Times are UTC | The clock is an input; dates and instants are UTC (CONTRACT-091) | Covered |
| 23 | `storage` and `directory` bindings | Not app vocabulary. A handler gets neither; the host refuses a document whose handler declares one (D-12) | Out of scope, stated |
| 24 | Connections | `umf.connect` stays with the studio (D-16) | Out of scope, stated |
| 25 | The studio's Python engine held to the same recorded cases as its JavaScript | CONTRACT-093 corpus and the studio's reference adapter | Covered |
| 26 | Timesheets host tests: concurrency, kill and restart, a changed app over existing rows | Host acceptance cases in CONTRACT-093; SD-911 gate; SD-007 | Closed |
| 27 | Re-admission of a changed release | SD-007 migrations; the host | Host-owned |
| 28 | Removal of the Node worker, `batten.nodehook`, four formats, `batten.bundle/2` | Batten's change, on SD-037, alone (Q-4). Not a UMF design item | Host-owned |
| 29 | Reading fewer rows, deferred by SD-050 | CONTRACT-090 | Covered |
| 30 | Several commits with compensation | Not needed by any case above; CONTRACT-908 sagas stay out | Out of scope, stated |

## 12. The studio's browser surface, and the package budget

The owner wants most authoring logic to run in the browser, and no all-rows engine
anywhere. The app builder (the studio) calls `umf-app` through the TypeScript interface:
validate on each save, evaluate on each edit, derive and preview on sample rows, and run
the checks. This section adds what that needs and no more.

| Need | Where |
| --- | --- |
| Run a document's checks in the browser, with no second loop in the studio (G1) | `app.run_case`, CONTRACT-092 "The check runner" |
| Preview what a host would do: handler answers, publications, selector effects, aggregate results (G2) | `app.preview`, CONTRACT-092 "The preview store" |
| The tree, the operator catalogue and a writer, so that `expr.mjs`, `words.mjs` and `ops.mjs` stop parsing (G5) | `app.parse`, `app.operators`, `app.serialize`, CONTRACT-091 |
| Undo, history regions, audit, a draft's lasting rows (G3) | The studio's, by diffing rows in and out. No `umf-app` change |
| `umf.ux`, `umf.connect`, `batten.*` validation, the typed edit operations (G6) | The studio's JavaScript. They move to `umf.app` 0.2.0 by the studio's migration (section 7) |

**Publishing and preview (owner, 2026-12-30).** The owner said yes to: it writes a
release bundle and a request, and CI or an operator admits it; batten never deploys apps
from inside an app. The studio therefore emits a release bundle plus a request, and
admission is outside the app. On republish, `app.plan` gives the migration plan from the old and
new documents (CONTRACT-092 "Release data steps and the migration plan"); applying it is
the host's. Preview is in the browser, through `app.preview` and `app.run_case`. There is
no shared preview for invited testers in this design; an operator may add a preview
environment later, as a host.

**The package budget (G4).** The studio's documents quote 44 MB for the UMF SDK's
WebAssembly build, and ADR-010 records about 6 s for a first load, measured once on
Linux x64. A page that validates on every save cannot ship either. The targets below are
**targets, not measurements**; nothing here has been built or timed.

| Item | Target | How it is measured |
| --- | --- | --- |
| Module size | `umf-app` with the core it needs: at most 10 MB uncompressed and 3 MB transferred with brotli. The pieces the browser cannot use, such as the PostgreSQL parser, are not in it (ADR-010 decision 2) | The built `.wasm` file's size, and the same file compressed with brotli at its default level, in the TypeScript package's build, reported in the CI run |
| Where it runs | In a Web Worker, never on the page's main thread. One asynchronous initialization per worker, then every call is a message with a JSON request and result. One worker per tab; sharing one across tabs is allowed, not required | A test that loads the package in a worker in Chromium and checks the main thread's longest task during load |
| Cold load | Compile and instantiate in at most 2 s on the reference machine, with no cached module | `performance.now` around the worker's initialization in headless Chromium, cache disabled, median of 10 |
| Warm load | At most 300 ms with the compiled module cached by the browser | The same, with the HTTP and compiled-module caches warm |
| `app.evaluate` on one rule | At most 5 ms median | 200 calls after 20 warm-up calls, on the example app's rules |
| `app.validate` on the example app (284 KB) | At most 200 ms median | The same |
| `app.derive` over 100 rows | At most 50 ms median | The same, over the example app's samples |
| `app.preview` of one action over 10,000 rows | At most 250 ms median | The same, at the row limit |

The reference machine is the CI runner for Linux x64 and a stated laptop class for the
browser run, named in the report. The benchmark lives in the TypeScript package's tests
and produces a report as a CI artifact, which is not committed. It is informative, not a
gate, until the owner sets one (CONTRACT-093, "Runs"). A number that misses its target is
reported, and ADR-010's mitigations (a precompiled or cached module, one asynchronous
initialization) are tried in that order.

## 13. Not verified

- No UMF code was written or run.
- The studio's tests were read, not run. Its `expr.mjs` was evaluated alone to confirm
  section 2.
- The example app's 25 access rules and 27 actions were not lowered one by one. That
  they all fit section 5 is an expectation, not a result.
- The effect of C-1 to C-14 and D-1 to D-11 on the example app is unknown until the
  studio's change report exists. D-2's effect on what a team member sees is the
  largest unknown.
- Whether the example app creates teams, and so needs the first membership row, was
  not checked action by action.
- The dependencies' sizes are other designs' estimates.
- Neither database gate run has been done.
- The package budget's numbers are targets. No size, load time or call time was measured, and the benchmark is not built.
- Which of the studio's `ops.mjs` operations, plain-words renderings and `umf.ux` checks use only the parse tree and the catalogue was read from the studio's own notes, not from its code here.
- The studio's data step shape was not read here, so what lowers (D-17) is stated by what a step does, not by its members. SD-007's MIG-G02 admits one parameter-free UPDATE with one assignment under `isNull(target)`; D-17's wider lowering is the owner's "set-based SQL in the migration" read as a decision within it, and it depends on a named SD-007 extension. Until then only a null-fill of one target lowers.
- A decimal carrier for the shared transport is not specified (`umf_core`'s `Value::Number` is binary64). A decimal field in
  scope or data of more than about 15 digits is text, so arithmetic and comparison on it give `EXPR_TYPE`. C-1 is exact end to
  end for expression literals and computed values only, not for stored decimal fields, until that carrier is specified.
- The expected 7 handlers and the effect of each widening are the studio's change report's reading of the formulas. No lowering has run, and the report says so. That a month lock by rule (a lock row plus entry row rules, no stepping) needs no write to the entries is stated here as a design, not checked against SD-035's row rules in code.
- The tables deployment does not compile an optional string field (`nullability` optional) or a `length` facet with `unit: codepoints` (`TABLES_FIELD_SHAPE`, and a blocking `UNKNOWN_FACET_UNIT` warning), so a document with one cannot be deployed for the database cases of `app.checks`. The `app.checks` fixture document's `note` is therefore required and has no length facet (`fixtures/app/checks`); the bind corpus keeps the optional, length-faceted `note`. A lowering step that maps them to a native column, or the tables extension accepting them, removes the workaround.
- `app.validate` uses the `jsonschema` crate (default features off) for the package schema. Its WebAssembly size and load
  time were not measured against the section 12 targets (module size, cold and warm load, `app.validate` on the example
  app). The `wasm32-unknown-unknown` build of `umf-core-wasm` compiles; nothing more is claimed.
- `app.derive` runs the whole `app.validate` on its document, including the `jsonschema` validation of the package, on every call. The
  cost per call, and what a host or the studio gains by validating once and deriving many times, is not measured.
- `app.lower` lowers only access rules and read sets. It emits the CONTRACT-090 read set without its `read` declarations (A2 binds them), with a fixed `page` of 100, and it does not
  emit `memberIn` (A9). Actions, handler reads, constraints and data steps are not lowered. `umf.tables` has no negation of `memberOfRole`, so D-22's `not` of a role test is
  refused in access rules (`APP_NOT_LOWERED`) and still lowers in preconditions. No Weft or PostgreSQL run has checked that the emitted row rules mean what `app.preview` computes from them.
- `app.preview` evaluates the lowered row rules itself. It does not serve paging, child nodes or the handler reads of A11.
- `app.validate` does not yet give `EXPR_TYPE` from the document's field types (CONTRACT-091 "Values and types" says a
  mismatch known from the document is reported at validation). It gives `EXPR_TYPE` only for the types a tree fixes by
  itself; a mismatch that needs a field's type is reported by `app.evaluate`.
- Nothing here is tested by CI; every rule stays `draft` until its fixtures exist (ADR-011).
- The Timesheets mapping in section 10 is from the counts above and from CONTRACT-092.
  The studio's daily-hours and week-submission rules were not read; PR 368's own
  engine has no studio code, so nothing says which of them need a handler. The change
  report (A7) and a lowering pass over the example app settle it.
- That a record no action writes has no write rule at all, so that no table command
  reaches it past the app's rules, is SD-035's default deny, and was not checked here.
- Whether PostgreSQL's `SERIALIZABLE` retry gives the handler path the guarantee stated in
  CONTRACT-092 under twelve concurrent calls is a host acceptance case, not yet run.
