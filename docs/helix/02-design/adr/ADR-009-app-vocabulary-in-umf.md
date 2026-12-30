---
ddx:
  id: ADR-009
  type: adr
  activity: design
  status: accepted
  authoring:
    home: repo
  links:
    - id: ADR-006
      kind: informed_by
    - id: SD-038
      kind: informed_by
    - id: CONTRACT-091
      kind: informed_by
    - id: CONTRACT-092
      kind: informed_by
    - id: CONTRACT-093
      kind: informed_by
---

# ADR-009: UMF specifies, lowers and interprets the app vocabulary

**Status:** accepted by the owner on 2026-12-30 (item 506: "Accept ADR-009"). The owner
also accepted its change lists and answered the questions of SD-038 section 8 that day.
Nothing is implemented. It follows
[ADR-010](ADR-010-pure-functions-one-interface-per-language.md) and does not restate
it. The design is [SD-038](../solution-designs/SD-038-app-vocabulary-specification.md);
its section 8 records the owner's answers to the questions specific to it.

## Problem

App documents carry their meaning in the `umf.app` extension: roles, derived values,
row access, samples, checks and actions, in the `umf.app.expr` expression language.
The only definition of that meaning is the studio's JavaScript. A host that runs
Python only cannot serve such an app, and nothing written exists for two readings to
agree with.

## Decision

1. UMF takes ownership of the `umf.app` package, as version 0.2.0, and writes its
   meaning as contracts:
   - [CONTRACT-091](../contracts/CONTRACT-091-app-expression-language.md):
     expressions, one typed version.
   - [CONTRACT-092](../contracts/CONTRACT-092-app-lowering-and-interpretation.md):
     the functions.
   - [CONTRACT-093](../contracts/CONTRACT-093-app-conformance-corpus.md): the corpus.

   The contracts are the authority, not the studio's JavaScript.
2. The database decides visibility and writes. UMF lowers access rules to row rules,
   actions to `tx/2` actions, and page data to read sets, and refuses by name what it
   cannot lower. The interpreter never filters rows for visibility and never writes.
3. The `umf.app` interpreter is UMF, as its own pure Rust crate, `umf-app`, outside
   `umf-core`, as ADR-010 decision 5 records. It is shipped through the Python and
   TypeScript interfaces.
4. Code that an app needs and that does not lower has one narrow place: an action bound
   to a registered handler under CONTRACT-900, with declared reads served as the person,
   a declared write frame that `app.admit_answer` checks, and the database's rules on
   every write (CONTRACT-092, "Handler actions"). This is the profile
   `umf.app.handler/1`. It is not CONTRACT-901's handler capability and claims none of
   that contract's enforced-effects qualification for ambient access; it claims
   enforcement of the answer's frame by `app.admit_answer`, plus the database's rules. UMF defines the shapes and the
   admission; it does not run the handler. A host that decides each call in code over
   every row is not this design, and its needs are mapped in SD-038 section 11.
5. The owner decided the change lists (CONTRACT-091 C-1 to C-14 and CONTRACT-092
   D-1 to D-11) as one decision, SD-038's Q-1, and answered Q-2 to Q-4 (the handler
   path, aggregate preconditions, and the host's interim) and the rest as SD-038
   section 8 records, on 2026-12-30. Track A and track B may be built. The contracts
   stay `draft` until ADR-011's checklist passes: a `Fixtures:` line under every
   normative rule and the database gates of CONTRACT-093 (ADR-010 decision 4) as
   evidence. `umf.app` 0.2.0 becomes selectable by a host only after they pass.

## Why

- **Over a Python port of the JavaScript:** two readings of an unwritten vocabulary,
  forever.
- **Over interpreting visibility and writes in UMF:** that makes UMF an application
  runtime, with a second write path beside the host's.
- **Over keeping the JavaScript's coercions:** they stop access rules and
  preconditions from lowering exactly.
- **Over an all-rows engine in each host's process:** every host would hold a second
  reading, decide in code over rows the person may not see, and bound reads by a row cap
  instead of a declared read set.
- **Over specifying only what the example app uses:** apps are written by an agent
  that uses any operator.

## Consequences

**Good.** A Python host can serve an app document with modules it already locks.
Checks and previews read through the same lowered row rules that the host serves.

**Costs.**

- About 22 to 27 weeks of UMF work on this design, handler actions (track C), the
  studio's browser surface (track D), release data steps and the plan (track E) and the preview store's 3.5 to 4 weeks included, on top of SD-035, SD-911, SD-037, Weft and ADR-010's shared
  dispatch (SD-038 section 9). SD-037 reaches `main` with its own pull request.
- The studio migrates its documents to 0.2.0.
- A registered handler is reviewed code in the host's process, which Python cannot
  confine. The design bounds what it may read and write; it does not sandbox it.
- The studio's JavaScript retires in two parts, matching ADR-010's retirement table:
  its code for the members this version covers retires when `umf-app` passes the app
  corpus through the WebAssembly interface. Its code for action steps, data steps and
  notify, which this version does not cover, retires when a later version covers them
  and passes its own corpus. Until then a host refuses a document that uses them, unless their behaviour is a declared
  handler action, or they are release data steps (D-17), which lower to set-based migration statements.
