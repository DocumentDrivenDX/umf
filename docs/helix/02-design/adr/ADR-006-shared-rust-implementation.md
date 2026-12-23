---
ddx:
  id: ADR-006
  type: adr
  activity: design
  authoring:
    home: repo
  links:
    - id: umf.prd
      kind: informed_by
    - id: umf.architecture
      kind: informed_by
    - id: ADR-002
      kind: references
    - id: ADR-004
      kind: references
    - id: ADR-005
      kind: references
    - id: CONTRACT-080
      kind: references
---

# ADR-006: Share UMF executable semantics through Rust

## Problem

Python generator distribution currently embeds the TypeScript implementation in
V8 through MiniRacer. Separately maintained Python kernels also duplicate shared
mechanics. The owner proposes moving UMF executable logic to Rust to remove the
Python JavaScript engine dependency while retaining a single source and supplying
a Rust CLI, Python bindings and Node/Bun bindings.

## Decision

Use Rust as the target implementation language for UMF-owned shared executable
semantics: model admission, exact values, serialization, registry mechanics,
validation, adapters, projections, generators and portable deployment/migration
planning. The authored metamodel remains rule authority under ADR-005. Rust
implements its compiler and generic execution mechanics; generated language
shapes and inert rules remain derived outputs.

Expose the same Rust operations through a native Rust command-line interface
(CLI), native Python bindings, Node/Bun bindings and browser WebAssembly (WASM).
Wrappers own host-value admission, exception/type presentation, loading and host
capabilities. Keep semantic decisions in Rust or authored model data. No Python
installation or Rust CLI operation may require V8, Node, Bun or embedded JavaScript
as a hidden fallback.

Generated Python clients remain standard-library-only under ADR-004. Their typed
expression construction and transport calls are generated boundary code. Consumer
connections, authorization, transactions and execution remain consumer-owned.
JavaScript presentation and build/test tools can remain in their host language;
UMF algorithms invoked by them move to Rust. This defines “all executable code”
as shared UMF engine logic, allowing the wrappers and generated clients requested
by the owner. New handwritten semantic implementations in wrappers are drift.

Supersede ADR-002's TypeScript engine preference and single-package restriction
for this migration; retain Bun for JavaScript development/tests and real-browser
verification. Preserve the public model/API wherever possible; explicitly version
unavoidable source, loading or behavioral changes. Migration occurs by qualified
operation families with one shipped owner per family.

## Why we chose this

### Over embedded JavaScript or a different JavaScript engine

These retain a JavaScript engine in Python and cannot supply an independently
native Rust CLI. Changing the engine relocates the dependency the owner wants
removed.

### Over separate Rust, Python and TypeScript implementations

Separate implementations multiply executable semantics. Bindings and generated
shapes preserve language ergonomics while sharing model rules and algorithms.
Cross-runtime tests remain necessary because host admission itself can lose meaning.

### Over a full rewrite before any cutover

Porting the generator's dependency closure first creates an independently useful
V8-free Python milestone. Once a Rust operation family owns the public runtime,
delete its superseded TypeScript semantic implementation and obsolete consumers. This prerelease cleanup
has no compatibility, differential-reference or archive retention obligation. Keep
purposeful host wrappers, examples, development tooling, static contracts and
explicit compiler interop; none may retain a second semantic owner.

## Consequences

Native Python and Node packages require platform binaries and installation tests.
The Rust CLI must work without Python or JavaScript installed. Browser delivery
requires a WASM loading contract and real browser tests. A Rust implementation
of a validator or parser does not inherit the old dependency's qualification.
External native compiler integrations retain explicit version/capability boundaries.

Provisional risk: PyO3/maturin, napi-rs and wasm-bindgen are proposed binding tools.
Their suitability for exact values, callbacks, cancellation, supported platforms
and synchronous APIs requires a bounded spike before freezing interfaces. Bun
compatibility requires UMF's own blocking tests. Tool and dependency versions are
selected and locked by that spike; no compatibility promise follows from this ADR.
If a tool fails, replace the binding mechanism without changing shared ownership.
A native-only dependency cannot silently remove an existing browser capability.

## Concern impact

The project runtime concern becomes Rust shared execution plus Bun/TypeScript
host tooling. Modularity checks must enforce Cargo and language-wrapper boundaries.
Fidelity, offline use, unknown retention, bounded execution and native oracles
remain unchanged. The architecture defines the module boundaries; the
[build plan](../../04-build/rust-migration-plan.md) defines cutovers and evidence.

## Windows and Intel Mac amendment — 2026-12-12

Owner decision: the published Node/Bun package must work on Windows, and Intel
Macs are dropped. No Windows addon is built. Windows runs the WASM build the
package already ships for browsers, so the Rust implementation stays shared.

| Computer | Node and Bun entry |
| --- | --- |
| Linux x86-64 and arm64, Apple silicon Mac | Native addon |
| Windows | WASM, chosen by the package without settings |
| Intel Mac | Refused on load, with one sentence saying so |

- The platform decides, never a failed load. Where the native addon is the
  engine, a missing or broken addon is an error and WASM does not replace it.
- Both engines offer the same public names with the same inputs, outputs and
  diagnostics. An operation WASM lacks refuses before it does any work, with code
  `WASM_CAPABILITY_UNAVAILABLE`. `createPostgresqlSqlEngine`, the PostgreSQL SQL
  engine inside UMF, is the only one. The SDK build fails if the public names
  differ in any other way.
- `UMF_INTERNAL_FORCE_WASM=1` forces the WASM route so tests can run it on Linux.
  It is internal and not a supported setting.
- CI installs the packed package on Windows and runs the shared conformance cases
  in Node and Bun when the package or this route changes, and nightly.

The [native hosts guide](../../../../bindings/core/README.md) describes the route
for users. Python wheels and the CLI are unaffected: they have no Windows build.

## WebAssembly-only TypeScript amendment — 2026-12-23

Owner decision, recorded in
[ADR-010](ADR-010-pure-functions-one-interface-per-language.md): TypeScript in
Bun, Node and browsers uses the WebAssembly build only, on every computer. The
native Node addon is dropped once the WebAssembly build passes every Bun and Node
suite, with the measured load time recorded, and the platform table of the
2026-12-12 amendment then no longer applies. Python keeps the native wheel; Go uses cgo over the C ABI.
`createPostgresqlSqlEngine` refuses in TypeScript with
`WASM_CAPABILITY_UNAVAILABLE`; the wheel and the CLI keep it.
