---
ddx:
  id: ADR-009
  type: adr
  activity: design
  status: draft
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

**Status:** proposed, for the owner's review. Nothing is implemented. It follows
[ADR-010](ADR-010-pure-functions-one-interface-per-language.md) and does not restate
it. The design is [SD-038](../solution-designs/SD-038-app-vocabulary-specification.md);
its section 8 holds the questions specific to it.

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
4. The contracts become normative only when the owner accepts their change lists
   (CONTRACT-091 C-1 to C-14 and CONTRACT-092 D-1 to D-11) as one decision. The
   design is accepted only after the native gate of CONTRACT-093 passes on
   PostgreSQL 18 and on Lakebase.

## Why

- **Over a Python port of the JavaScript:** two readings of an unwritten vocabulary,
  forever.
- **Over interpreting visibility and writes in UMF:** that makes UMF an application
  runtime, with a second write path beside the host's.
- **Over keeping the JavaScript's coercions:** they stop access rules and
  preconditions from lowering exactly.
- **Over specifying only what the example app uses:** apps are written by an agent
  that uses any operator.

## Consequences

**Good.** A Python host can serve an app document with modules it already locks. The
browser preview and the host share one meaning of visibility and of writes.

**Costs.**

- About 9 to 9.5 weeks of UMF work on this design, on top of SD-035, SD-911, SD-037
  and Weft (SD-038 section 9).
- The studio migrates its documents to 0.2.0.
- The studio keeps its JavaScript for action steps, data steps and notify until a
  later version covers them.
