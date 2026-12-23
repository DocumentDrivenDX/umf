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

# ADR-009: UMF specifies and implements the app vocabulary

**Status:** proposed, for the owner's review. Nothing is implemented. The design is
[SD-038](../solution-designs/SD-038-app-vocabulary-specification.md); its section 9
holds the open questions.

## Problem

App documents carry their meaning in the `umf.app` extension: roles, derived values,
row access, samples, checks, action steps and data steps, in the `umf.app.expr`
expression language. The only definition of that meaning is the studio's JavaScript.
A host that runs Python only cannot serve such an app, and nothing can check that two
implementations agree, because there is nothing written to agree with.

## Decision

1. UMF takes ownership of the `umf.app` package and writes its meaning as contracts:
   [CONTRACT-091](../contracts/CONTRACT-091-app-expression-language.md) for
   expressions, [CONTRACT-092](../contracts/CONTRACT-092-app-runtime-semantics.md) for
   what an app means when it runs, including which parts lower to UMF tables and
   actions, and [CONTRACT-093](../contracts/CONTRACT-093-app-conformance-corpus.md) for
   the corpus that proves an implementation. Where the JavaScript is unclear or looks
   wrong, the contracts list the item as open instead of choosing.
2. The contracts are the authority. Neither the studio's JavaScript nor UMF's code is.
3. UMF implements the vocabulary once, in its Rust core, following ADR-006. Each
   language uses it through its own thin interface: Python (native binaries),
   TypeScript (WebAssembly, for Bun, Node and browsers), and Go (cgo over a C ABI to
   the native core, linked as a static library, JSON in and out; decided by the owner,
   not yet built). No language layer reimplements it, and no interface calls another.
4. Every core operation takes data and returns data, with no callbacks into the host,
   so that the C ABI (for Go) and WebAssembly (for TypeScript) carry it unchanged.
5. One corpus runs on the core and through every interface.

## Why

- **Over a Python port of the JavaScript:** two implementations of an unwritten
  vocabulary, forever.
- **Over a JavaScript engine on the host:** ruled out by the owner.
- **Over a hand-written implementation per language:** against the one-core rule, and
  each would drift.
- **Over specifying only what the one example app uses:** apps are written by an agent
  that uses any operator.

## Consequences

**Good.** A Python host can compute an app's meaning with a wheel it already locks. The
browser preview and the server run the same code. Differences become fixtures.

**Costs.** About 11.5 to 12.5 weeks of UMF work after the owner's answers (SD-038
section 10). Serving apps to many people also needs a `tx/2` executor whose decisions
are in the core, and, for most of the studio's access rules, a row rule kind that UMF
does not have. Until the Go interface exists, Go consumers cannot use the evaluator.
