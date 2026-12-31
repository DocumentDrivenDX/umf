# Rust crates

UMF's Rust workspace is the implementation behind the native library, CLI, Python extension, Node/Bun addon and browser WASM host. It owns shared document and registry semantics, compiler operations, and the native adapter operations exposed by those hosts. The current UMF document/core version is 0.10.0.

The workspace library and CLI crates (`umf-core`, `umf-codegen`, `umf-core-wire`, `umf-tagged-wire`, `umf-metamodel`, `umf-metamodel-cli`, `umf-cli`, `umf-graphql`, `umf-truss-storage`, and `umf-app`) are published on crates.io (the repository manifests keep `publish = false` so releases go through `scripts/registry/workspace-crates.py`, which packages the patched fork dependencies as `umf-*` crates). Depend on them from crates.io by version (for example `umf-core = "<version>"`), by release tag (`umf-v<version>`), or locally via a path dependency:

```toml
[dependencies]
umf-core = { path = "../umf/crates/umf-core" }
```

The workspace contains `umf-core`, `umf-core-wire`, `umf-tagged-wire`, `umf-codegen`, `umf-metamodel`, `umf-metamodel-cli`, `umf-cli`, `umf-graphql`, `umf-truss-storage` and `umf-app`. `umf-core-wire` exposes selected operations over the tagged UTF-16 transport. `umf-cli` is a binary package; run it from the checkout. For example:

```sh
cargo run --locked -p umf-cli -- graphql --capabilities
```

With Rust 1.90.0 installed, build and test the workspace's default package selection:

```sh
cargo build --locked
cargo test --locked
```

Build the CLI with the native PostgreSQL parser when using its SQL capability:

```sh
cargo build --release --locked -p umf-cli --features native-postgresql
cargo run --locked -p umf-cli --features native-postgresql -- postgresql sql --capabilities
```

The optional native PostgreSQL feature also requires a C toolchain and libclang at build time.

The equivalent explicit test selection is:

```sh
cargo test --locked -p umf-core -p umf-core-wire -p umf-tagged-wire \
  -p umf-codegen -p umf-metamodel -p umf-metamodel-cli -p umf-cli -p umf-graphql -p umf-truss-storage -p umf-app
```

A compact example using the RDF API:

```rust
use umf_core::{rdf::{export_rdf_nquads, import_rdf_nquads, RdfRuntime}, Context, Utf16};

let mut context = Context::ordinary();
let runtime = RdfRuntime::new(&mut context).expect("load embedded RDF resources");
let source = "<urn:subject> <urn:predicate> \"value\" .\n";
let document = import_rdf_nquads(
    &runtime,
    &source.encode_utf16().collect::<Vec<_>>(),
    &Utf16::from("example"),
    None,
    &mut context,
).expect("import N-Quads");
let exported = export_rdf_nquads(&runtime, &document, Some(true), &mut context)
    .expect("export N-Quads");
assert_eq!(exported.to_utf8().expect("UTF-8 source"), source);
```

## Using the codegen engine from another crate

`umf-codegen` is published on crates.io alongside `umf-core`. Depend on it from crates.io by version, or from GitHub by release tag (`umf-v<version>`) rather than a branch.

`umf-codegen` depends on `umf-core` with `default-features = false, features = ["full-core"]` and exposes an `embedded-adapters` feature (`default = ["embedded-adapters"]`) that forwards `umf-core/embedded-adapters` (the JSON-LD, RDF, and regex stack). Table lifecycle, deployment, and migration callers do not need those adapters and can disable default features:

```toml
# From crates.io:
[dependencies]
umf-core = { version = "<version>", default-features = false, features = ["full-core"] }
umf-codegen = { version = "<version>", default-features = false }
```

```toml
# Or from a GitHub release tag (no [patch.crates-io] table needed with default-features = false):
[dependencies]
umf-core = { git = "https://github.com/DocumentDrivenDX/umf", tag = "umf-v<version>", default-features = false, features = ["full-core"] }
umf-codegen = { git = "https://github.com/DocumentDrivenDX/umf", tag = "umf-v<version>", default-features = false }
```

If you also depend on `umf-core` directly, keep `default-features = false` there too: `umf-core`'s default features enable `embedded-adapters`, and Cargo unifies features across the dependency graph.

UMF owns the fixed resource cohort the engine compiles against, so the caller supplies no resource files. `CodegenResources::release` builds the nine-resource baseline (what `CodegenResources::new` receives from callers that do not use sagas) from the exact bytes embedded in this UMF source; `CodegenResources::release_with_sagas` additionally opts into the saga package, as `umf codegen` does:

```rust
use umf_codegen::{release_manifest_sha256, release_resource_digests, CodegenEngine, CodegenResources};
use umf_core::Context;

let mut ctx = Context::catalog();
let resources = CodegenResources::release(&mut ctx).expect("UMF's fixed resources");
let engine = CodegenEngine::new(&resources);
// Record exactly which cohort this build compiled with.
let cohort = release_manifest_sha256();
let files = release_resource_digests(); // (name, sha256) for all ten resources
```

The cohort is ten resources: nine source resources (`core.schema.json`, `core.reference-schema.json`, `core.package-schema.json`, `core.constraints.json`, `core.domain-policy.json`, and the `tables`, `actions`, `binding` and `stable-binding` `*.package.json` files) plus `saga.package.json`. `umf_codegen::release_resources()` returns all ten as named raw bytes (`ReleaseResource { name, source_path, bytes }`, with `sha256()`), and `release_manifest_json()` is the canonical manifest whose SHA-256 is `release_manifest_sha256()`; both cover all ten whichever constructor is used. These names and digests are the same ones reported by `umf codegen --version` and the Python `umf_codegen` wheel manifest. The accessor uses no filesystem, clock or thread.

Published crates.io releases of `umf-core` depend on published `umf-*` fork crates, so crates.io consumers need no `[patch.crates-io]` table even with `embedded-adapters` enabled. Only when depending on this GitHub repository directly **with `embedded-adapters` enabled** (the default on `umf-codegen` and `umf-core`), UMF builds against patched copies of `hashbrown` 0.12 and 0.13, `json-ld-compaction`, `json-ld-context-processing`, `json-ld-core`, `json-ld-expansion`, `json-ld-syntax`, and `json-syntax`, applied through the `[patch.crates-io]` table in the repository's root `Cargo.toml` (sources under `crates/umf-core/vendor`; see `VENDOR-NOTES.md` there). Cargo does not apply a dependency's `[patch]` table transitively, so a downstream workspace using git dependencies with `embedded-adapters` enabled must repeat that table, pointing at the same UMF release tag:

```toml
[patch.crates-io]
hashbrown-012 = { package = "hashbrown", version = "=0.12.3", git = "https://github.com/DocumentDrivenDX/umf", tag = "umf-v<version>" }
hashbrown-013 = { package = "hashbrown", version = "=0.13.2", git = "https://github.com/DocumentDrivenDX/umf", tag = "umf-v<version>" }
json-ld-compaction = { git = "https://github.com/DocumentDrivenDX/umf", tag = "umf-v<version>" }
json-ld-context-processing = { git = "https://github.com/DocumentDrivenDX/umf", tag = "umf-v<version>" }
json-ld-core = { git = "https://github.com/DocumentDrivenDX/umf", tag = "umf-v<version>" }
json-ld-expansion = { git = "https://github.com/DocumentDrivenDX/umf", tag = "umf-v<version>" }
json-ld-syntax = { git = "https://github.com/DocumentDrivenDX/umf", tag = "umf-v<version>" }
json-syntax = { git = "https://github.com/DocumentDrivenDX/umf", tag = "umf-v<version>" }
```

The two `hashbrown` entries need their exact `version` pins: the UMF repository holds both 0.12.3 and 0.13.2, and Cargo rejects a git patch that matches more than one version.

The public support boundary is expressed by each operation's API and capability checks. Callers provide explicit external parser/compiler callbacks where required; Rust owns UMF validation, admission, projection, receipt and recovery decisions. See the [host binding guide](../bindings/core/README.md) for Python, Node/Bun, WASM and CLI entry points.
