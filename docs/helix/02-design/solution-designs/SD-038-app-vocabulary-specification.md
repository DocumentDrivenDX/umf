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
    - id: CONTRACT-091
      kind: informed_by
    - id: CONTRACT-092
      kind: informed_by
    - id: CONTRACT-093
      kind: informed_by
    - id: CONTRACT-911
      kind: informed_by
    - id: CONTRACT-912
      kind: informed_by
    - id: CONTRACT-913
      kind: informed_by
---

# SD-038: A specification and corpus for the app vocabulary

**Status:** proposed, for the owner's review. Design only: no code, schema or fixture
is added. The decision is [ADR-009](../adr/ADR-009-app-vocabulary-in-umf.md). The
exact rules are [CONTRACT-091](../contracts/CONTRACT-091-app-expression-language.md)
(expressions), [CONTRACT-092](../contracts/CONTRACT-092-app-runtime-semantics.md)
(what an app means when it runs) and
[CONTRACT-093](../contracts/CONTRACT-093-app-conformance-corpus.md) (the corpus).
Section 9 holds the questions for the owner.

## The rule this design follows

UMF has one implementation core, in Rust. Each language uses UMF through that
language's own interface, a thin package over the core: Python through a package with
native Rust binaries, TypeScript (Bun, Node, browsers) through a package with
WebAssembly binaries, and Go through cgo over a C ABI to the native core, linked as a
static library, with JSON in and JSON out. The Go interface is decided by the owner and
not yet built. WebAssembly is for the TypeScript interface only. Consumers do not mix
interfaces: no language calls through another language's interface. No language layer
reimplements logic. The specification is the authority
over the core, and the conformance corpus runs through every interface to show each is
faithful to the core and the core to the specification. Section 4a lists where this
design, or what it builds on, does not yet meet the rule, with a plan for each.

## 1. The terms

| Term | Meaning |
| --- | --- |
| The studio | The app builder that registers the `umf.app`, `umf.ux` and `umf.connect` packages today and runs them in JavaScript |
| App document | A UMF document whose `umf.app` extension describes an app: roles, derived values, access, samples, checks, steps |
| Host | The server process that serves an app to people. The host this design is for runs Python only, with a locked set of modules, and no Node or JavaScript engine |
| Evaluator | The code that computes what an app document means: expressions, derived values, visibility, action steps, checks. In this design, part of UMF's Rust core |
| Interface | One language's thin package over the Rust core. It converts values and errors and adds no semantics |
| Lowering | Turning a construct into UMF's native forms (row rules, table commands, `umf.actions` effects) so the database enforces it |

## 2. The problem

An app document is declarative, but nobody has written down what it declares. Its only
definition is the studio's JavaScript. A host that cannot run JavaScript cannot serve
it, and a second implementation has nothing to be checked against.

**Evidence.** Read from the studio's repository at commit `704c79c` and from UMF `main`
at `460c8dbf`.

- **The meaning is code.** The evaluator is `expr.mjs` (310 lines), `engine.mjs` (590),
  `steps.mjs` (107), `model.mjs` (161), `checks.mjs` (118), `notify.mjs` (84), and the
  `umf.app` half of `semantics.mjs` (788 lines with `umf.ux`). The package files carry
  one paragraph of prose each, and their `evidence` member points at the studio's tests.
- **The corpus is thin.** One example app (`timesheets.umf.json`, 284 KB: 85 derived
  values, 25 access rules, 27 actions, 7 checks with 54 steps, no action steps and no
  data steps). The studio's unit tests touch the expression operators in one test of 14
  assertions; steps are covered by about 20 tests that run through the studio's server.
- **The studio's own two stores disagree.** The memory store returns rows in insertion
  order; the PostgreSQL store returns them `ORDER BY` the key under the database's
  collation. `first`, `last`, `map` and `join` can therefore give different answers in
  the browser preview and on the server.
- **Some answers depend on the host.** Evaluating the studio's `expr.mjs` on its own:
  `{"var": "row.constructor"}` returns a JavaScript function; `now` and `today` read the
  host clock when none is given; `parse-date` falls back to the host's date parser and
  time zone; minted keys use the time and a random number.
- **Some answers look wrong.** `add-days` of null is the text `NaN-NaN-NaN`; `distinct`
  throws on the text `"[x"`; `null < 5` is true; `"10" > "9"` is false; `null in "a null
  b"` is true; NaN crosses JSON as null; an error in a step's `where` silently drops the
  row; derived values stop after three passes with no diagnostic.
- **Visibility is computed after reading everything.** The engine reads every row of
  every record, computes derived values over all of them, then filters. A Python host
  cannot do that for many people without the database enforcing the filter, and UMF's
  row rules cannot express most of these access rules today: they cannot compare a
  field with a value, and they refuse cycles (`TABLES_POLICY_CYCLE`).
- **UMF's action executor cannot run steps yet.** At the version a host locks
  (0.10.24), `umf_access` accepts only `umf.actions.tx/1`; contracts 911 to 917 pass
  only on a simulator inside a Rust unit test.
- **The studio proposes this move itself.** Its upstream proposal 6 asks UMF to take
  ownership of `umf.app` and its semantics, "with the studio as its first host and its
  test suite as the conformance tests". Its ADR-003 makes action steps a `umf.actions`
  handler profile for that reason.

## 3. What UMF has to build on

| Piece | Where | Use here |
| --- | --- | --- |
| One Rust owner for executable semantics, with Python, Node and browser interfaces | ADR-006, `docs/helix/04-build/rust-migration-plan.md` | The evaluator is one more Rust crate behind the same interfaces |
| Rules as `{language, version, expression}` | CONTRACT-900 | `umf.app.expr` already uses this shape |
| Typed table expressions and row rules | CONTRACT-081 | The lowering target for access rules |
| Signed person and in-app roles | CONTRACT-087 | `memberOfRole` and `owner` against the signed subject |
| `tx/2`, `sets/1`, `emit/1`, `insert/1` | CONTRACT-911 to 914 | The lowering target for preconditions, steps and notify |
| Gregorian dates | CONTRACT-066 | The calendar under the date operators |
| Shared fixture corpora with adapters | `fixtures/actions`, `fixtures/actions-tx` | The corpus format follows them |

## 4. The proposal

1. **UMF owns `umf.app`.** Its package moves to `spec/extensions/app/` with its schema,
   and its meaning is the three contracts. `umf.ux` and `umf.connect` stay with the
   studio; CONTRACT-092 specifies only the parts of them that evaluate expressions or
   change rows (question Q-1).
2. **The specification is the authority.** Not the studio's JavaScript and not UMF's
   Rust. Where the JavaScript is ambiguous, nondeterministic or looks wrong, the
   contracts mark the item open (O-1 to O-17, R-1 to R-18) with a recommendation,
   instead of choosing. A difference found by testing that the contracts do not settle
   is a bug in the contracts.
3. **One implementation, in the Rust core.** A crate `umf-app` holds the evaluator:
   expressions, the snapshot (derived values and visibility), actions, steps, notify,
   data steps, checks, an in-memory store, the `umf.app` semantic validator, and the
   lowering classifier. It is exposed through the Python interface (the `umf-core`
   wheel, which hosts already lock) and the TypeScript interface (WebAssembly, which the
   studio's browser code uses for previews and authoring), and later the Go interface
   (cgo over the C ABI).
   No language layer has its own evaluator (question Q-3).
4. **An interface any language can wrap.** Every operation is a pure function from data
   to data (CONTRACT-092, "Interface shape"): document, rows, identity, clock and fresh
   keys in; values, outcome, keyed writes and messages out. No callbacks into the host,
   no host clock, no randomness, no handles that are not data. Values cross as canonical
   JSON with tokens for NaN and missing values; errors cross as codes. That is what the
   C ABI that Go uses and the WebAssembly that TypeScript uses can both carry without a
   per-language reimplementation, so the Go interface needs nothing from this design
   beyond what Python and TypeScript need.
5. **One corpus, run through every interface.** CONTRACT-093: expression cases, runtime
   scenarios and validation cases, built first from the studio's tests and example app.
   It runs on the core, through the Python interface, through the TypeScript interface
   in Bun, Node and Chromium, through the Go interface once it exists, and nightly on
   PostgreSQL through the lowering. Each adapter uses only its own language's
   interface. While the studio's JavaScript exists, an adapter in the studio's
   repository runs the same files and reports its answers as `reference` values.
6. **A stated boundary with UMF actions.** Each construct is lowered to UMF's native
   forms where the lowering gives the same answer for every input, and interpreted by
   the evaluator inside the transaction otherwise. Section 5. The classifier and the
   lowering are in the core; a Python host reaches both through the Python interface.

## 4a. Where the rule is not yet met

| Deviation | Where | Plan |
| --- | --- | --- |
| The studio's JavaScript evaluator is a separate implementation of this vocabulary | The studio | It becomes a reference adapter during stage 1, outside UMF, and is deleted in stage 7 when the studio uses UMF's TypeScript interface |
| UMF's TypeScript tests run against a Node native addon, not the WebAssembly package | `bindings/core/node`, AGENTS.md test instructions | The app corpus's TypeScript adapter loads the WebAssembly entry. Whether the native addon stays an interface is question Q-10 |
| A hand-written TypeScript action executor serves as the oracle for `fixtures/actions` | `scripts/actions-reference` | Outside this design. Keep it until a Rust `tx` executor passes those fixtures through every interface, then retire it (question Q-3) |
| The `tx/1` action executor that a Python host would use for lowered effects is written in Python | `python/umf_access/src/umf_access/native_actions.py` | Outside this design. The decisions of a `tx/2` executor (receipts, horizon, set selection, emit ids) belong in the core, with the Python interface doing only the database calls (question Q-11) |
| The Go interface does not exist | — | Decided and required: cgo over a C ABI to the native core. This design needs nothing language-specific from it (proposal item 4); the corpus runs through it once it exists. Section 4b |

## 4b. The Go interface

The owner decided that Go uses cgo over a C ABI to the native Rust core, linked as a
static library, with JSON in and JSON out. This design adds no Go-specific requirement:
each operation of section 4 becomes one C function taking a JSON byte buffer and
returning one, plus a function that frees what the core returned. The Go interface is
not designed here beyond that.

| Risk | Plan |
| --- | --- |
| A static library is needed per platform (Linux x86_64 and aarch64, macOS arm64 at least), built for the C toolchain each Go consumer links with | Build the libraries in the release workflow on the same matrix as the Python wheels, and publish them with checksums |
| cgo needs a C toolchain at build time, and cross compilation needs one per target | Ship prebuilt libraries per target, so a Go consumer does not need Rust; document the toolchain each target expects |
| Two Rust static libraries in one Go binary (UMF and weft) can each carry Rust's standard library and clash at link time | Build one combined static library exposing both C ABIs, or prove in CI that two link together |
| Memory and panics across the C boundary | The core owns every buffer it returns and frees it on request; a panic is caught at the boundary and returned as an error code, never unwound into Go |
| The CI matrix grows by one language and several targets | Run the Go adapter of CONTRACT-093 on Linux x86_64 on every pull request, and on the other targets nightly |

## 5. The boundary with UMF actions

The full table is CONTRACT-092 section "Lowering to UMF tables and actions". In short:

| Lowered (the database enforces it) | Interpreted (the evaluator computes it) |
| --- | --- |
| Access rules without `when`, and `when` rules of the forms `row.f == user.key` and "through a relationship to a row with `f == user.key`" | Access `when` rules comparing fields with values or using derived values, until UMF has a row rule kind for them |
| Recipe effects, as `tx/2` exact-key effects | Derived values, always; they are never stored |
| Preconditions whose operators mean the same in SQL | Other preconditions, evaluated in the transaction before any write |
| Step `update`/`delete` with a lowerable `where` and constant values, as `sets/1` with `limit: 256` | Steps with computed values, and `create ... from`: the evaluator selects rows and computes values, the host applies keyed writes in the same transaction |
| Notify steps, as `emit/1` | Checks, on samples; data steps, in the migration's transaction |

Two rules hold the boundary safe:

- **Same answer or no lowering.** A lowering is admitted only when its result equals
  the contract's for every input. CONTRACT-091's coercions (`"1.0" == 1`, null as 0 in
  comparisons) do not hold in SQL, so many comparisons lower only for typed fields of
  one domain, and the classifier must prove that from the document.
- **Interpreted visibility only narrows.** When an access rule does not lower, the
  database enforces the role part, and the evaluator narrows further. A person reading
  the table directly then sees more than the app shows. A host profile can forbid that
  with strict mode (question Q-5).

This also says what UMF needs before a host can serve the studio's apps with no
JavaScript: a `tx/2` executor that runs inside the host's transaction (today absent;
proposed in SD-911, not yet merged), and either a row rule kind that compares a field
with a value (proposed in SD-035, not yet merged) or the acceptance that such apps run
only in non-strict mode. A per-person snapshot served by the host, which the studio's
page reads today, is proposed separately in SD-037 with CONTRACT-090; this design's
snapshot (CONTRACT-092 "Reading") is what such a snapshot would compute for an app
document.

## 6. Alternatives rejected

| Alternative | Why not |
| --- | --- |
| Port the JavaScript to Python by hand | Two implementations of an unwritten vocabulary that must agree forever, and the browser keeps the JavaScript. Quick to start, and it does not end |
| Keep the JavaScript and run it in an embedded JavaScript engine on the host | The owner ruled out a JavaScript engine on the backend |
| A hand-written TypeScript (or Go) implementation beside the Rust core | Against the rule: two implementations again, where the WebAssembly interface already gives TypeScript the core. Kept as question Q-3 in case this reading of the owner's intent is wrong |
| Go through the WebAssembly build in a Go WebAssembly runtime | Considered and rejected by the owner: WebAssembly is for the TypeScript interface only; Go links the native core |
| A host-side callback store, as the JavaScript engine has (`all`, `insert`, `update`, `remove`) | A callback from the core into the host is hard to carry through a C ABI and WebAssembly, and would tempt each language to implement store logic. The core takes rows as data and returns writes as data instead |
| Compile every app to SQL and drop the evaluator | Derived values over related rows, computed step values and checks on samples have no faithful SQL form today, and the browser preview has no database |
| Specify only what the example app uses | The studio's authoring agent writes new apps with any operator; an unspecified operator is the same problem again |
| Make the JavaScript's current answers normative, quirks and all | Host-dependent answers have no single value to make normative, and some answers are plainly defects. They are listed as open instead, with the JavaScript's answer kept as `reference` in the corpus |
| Fold `umf.app` steps into `umf.actions` recipes | The studio's ADR-003 rejected it for good reason: recipes are UMF's, steps need computed values. Steps stay a handler profile, and lower to recipes where they can |

## 7. Compatibility and versioning

- **Core document version** stays 0.10.0. Nothing changes for documents without
  `umf.app`.
- **The package id stays `umf.app`.** UMF takes over version 0.1.0 as published by the
  studio, so existing app documents keep validating.
- **Two behaviours, one implementation.** CONTRACT-091 and CONTRACT-092 describe
  `umf.app` 0.1.0 and `umf.app.expr/1`. Decisions on the open items fall into two
  kinds (question Q-2):
  - *No deterministic answer exists today* (host clock, host date parser, object
    members through `var`, random keys, store row order). These are fixed in 0.1.0
    itself, because there is no single 0.1.0 answer to preserve. Where a fix changes
    what a document computed before, the validator reports it.
  - *A deterministic answer that looks wrong* (`NaN-NaN-NaN`, `null < 5`, silent row
    drops, three derived passes). These stay as they are in 0.1.0 and change only in a
    new version, `umf.app` 0.2.0 with `umf.app.expr/2`. A document declares the version
    it means.
- **Moving a document to 0.2.0** is a reported migration: the evaluator runs the
  document's own checks and samples under both versions and lists every value that
  differs, so no meaning changes silently.
- **The handler profile** `{id: "umf.app", version: "0.1.0"}` with handler
  `steps:<action id>` is kept, and versioned with the package.
- **Diagnostic codes** of the studio's validator are kept, and become part of the
  profile.
- **The interfaces.** The evaluator is new API in the `umf-core` wheel and in UMF's
  TypeScript package, with the same operations and the same JSON shapes in both, and
  later in Go. It needs no new Python dependency and no new wheel in a host's lock.
- **The studio** switches its browser code to UMF's TypeScript package and deletes
  its JavaScript evaluator once the TypeScript interface passes the corpus. Until then
  the studio's JavaScript is a reference, not a second implementation UMF maintains.
- **CHANGELOG.** Each stage that ships code adds an `Unreleased` entry. This design adds
  none: it changes no behaviour.

## 8. The conformance fixtures that would prove it

CONTRACT-093 has the format, the adapter rules and the named cases. The corpus proves
three different things, and each needs its own cases:

1. **The specification is complete.** Every operator, every coercion rule and every
   context in CONTRACT-092's scope table has a case. Every open item has a case with
   the JavaScript's answer as `reference`, scored once the owner decides it.
2. **The interfaces are faithful.** The same files pass through the Python interface,
   the TypeScript interface, and the Go interface once it exists, including the value
   tokens for NaN and missing values, which are where conversions fail.
3. **The lowering is exact.** Runtime scenarios run on the in-memory store and on
   PostgreSQL through the lowering, and must give the same outcomes and rows.

Examples, from the first files: `round-negative-half` (`round(-2.5)` is `-2`),
`eq-exponent-text` (`"1e3" == 1000` is false), `gt-text-digits` (`"10" > "9"` is false,
open O-7), `add-days-null` (open O-14, reference `NaN-NaN-NaN`), `derived-chain-depth-4`
(open R-8), `bound-256-refuses`, `refusal-undoes-all`, `rows-key-order` (open R-3), and
one scenario for each of the example app's seven checks.

## 9. Questions for the owner

Each has a recommendation. The detailed items O-1 to O-17 and R-1 to R-18 in the
contracts each carry their own.

| Id | Question | Recommendation |
| --- | --- | --- |
| Q-1 | Does UMF take ownership of `umf.app`, and leave `umf.ux` and `umf.connect` with the studio? | Yes. Take `umf.app`, which has meaning any host needs. Leave the others, whose meaning is presentation and HTTP, and specify only their expression contexts |
| Q-2 | How are the open items applied: fix host-dependent ones in 0.1.0 and the rest only in 0.2.0, as section 7 proposes? | Yes. The alternative, making every 0.1.0 quirk permanent, keeps defects; fixing all in place changes stored apps silently |
| Q-3 | Is the TypeScript interface only the Rust core over WebAssembly, with no hand-written TypeScript evaluator kept in parallel, even as a test oracle? This design assumes so | Yes. UMF's existing hand-written TypeScript action executor (`scripts/actions-reference`) is outside this design: keep it as an oracle until a Rust `tx` executor passes `fixtures/actions` through every interface, then retire it |
| Q-4 | Numbers: keep binary64 (O-1), or move to exact decimals? | Binary64 in 0.1.0, for parity with stored apps. Decide decimals for 0.2.0, since apps sum money |
| Q-5 | Strict mode: must a multi-person host refuse an app whose access rules do not all lower (R-16)? And should UMF add a row rule kind comparing a field with a value? | Strict on multi-person hosts, narrowing allowed for previews and single-person hosts. Yes to the rule kind, as SD-035 proposes; it is what the studio's apps need most |
| Q-6 | Derived values: keep three passes (R-8), or order by dependency and refuse cycles? | Dependency order with cycle refusal, in 0.2.0. Record today's answers for depths 1 to 4 |
| Q-7 | Row order (R-3, O-16)? | Ascending key, typed, text by code point, in 0.1.0, since there is no single answer today |
| Q-8 | Limits (O-17, R-18)? | Adopt CONTRACT-091's table, and a per-record row bound in the host profile |
| Q-9 | Does the studio's reference adapter live in the studio's repository, so UMF's CI never runs the studio's JavaScript? | Yes |
| Q-10 | Is the Node native addon (`bindings/core/node`) a TypeScript interface alongside the WebAssembly package, or retired in favour of it? | The app corpus uses the WebAssembly entry either way. Retire the addon only after its users are moved; that is outside this design |
| Q-11 | Do the decisions of the `tx/2` action executor that the lowering needs live in the core, with `umf_access` reduced to database calls? | Yes. Otherwise the Python and TypeScript sides each need their own executor logic, against the rule |

## 10. The plan

| # | Stage | Where | Proves | Size |
| --- | --- | --- | --- | --- |
| 0 | The owner answers section 9; the contracts are amended | UMF | — | 2 days of work |
| 1 | The corpus: schema, README, cases from the studio's tests and example app, one case per open item; the studio's reference adapter fills `reference` values | UMF and the studio | Every case runs on the JavaScript | 2 weeks |
| 2 | `umf-app` expressions: parser, validator, evaluator, limits | UMF | The expression corpus on the crate | 2 weeks |
| 3 | `umf-app` runtime: index, snapshot, access, actions, steps, notify, data steps, checks, memory store | UMF | The runtime corpus on the crate, including the example app's seven checks | 3 weeks |
| 4 | Interfaces: the `umf-core` wheel and the TypeScript package over WebAssembly, with the same operations and JSON shapes; adapters in `python/tests` and `tests/app`, the browser run | UMF | The same corpus through both interfaces | 1.5 weeks |
| 4g | The Go interface: the same operations over the C ABI, through cgo; a Go adapter for the corpus | UMF | The same corpus through Go | The adapter is about 3 days; the C ABI and the static library builds are shared with every other UMF operation and not sized here |
| 5 | The `umf.app` package in `spec/extensions/app/`, its semantic validator in Rust, registered by UMF | UMF | The validation corpus | 1 week |
| 6 | The lowering classifier and strict mode; lowering of access, preconditions, set steps and notify | UMF | Runtime scenarios on PostgreSQL match memory | 2 to 3 weeks, after a `tx/2` executor exists in `umf_access` |
| 7 | The studio uses the TypeScript package; its JavaScript evaluator and reference adapter are deleted | The studio | The studio's tests pass on UMF's evaluator | 2 weeks |

UMF's part is about 11.5 to 12.5 weeks after stage 0, stage 6 excluded from the
critical path until the executor exists. Rough size of the Rust: 1,200 lines for
expressions, 3,000 for the runtime, 1,000 for the validator, from the JavaScript's
1,370 lines of evaluator and about 350 of validator. These are estimates from reading.

A host can use stages 2 to 4 without stage 6: it can compute derived values and run
checks with the wheel, but it cannot serve the studio's apps to many people until
stage 6 lowers their access rules.

## 11. Not verified

- The Go interface's C ABI and its builds were not designed or tried; section 4b lists
  the risks from reading only.
- No line of UMF code was written or run for this design. The studio's `expr.mjs` was
  evaluated on its own to confirm the behaviours in section 2; the engine, steps and
  checks were read, not run.
- The studio's tests were read, not run. The count of tests covering steps is from
  reading their names.
- Whether each kind of access rule in the example app lowers exactly was not checked
  rule by rule. The table in section 5 is by kind.
- Which `umf.ux` and `umf.connect` members evaluate expressions was taken from the
  validator's lists of variables; a member it does not check may be missed.
- Weft's lowering of `tx/2` effects at the current version was not examined.
