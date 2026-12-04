# Changelog

Releases are cut by pushing a tag `umf-vX.Y.Z` (see AGENTS.md). Rust, SDK, `umf-core`, `umf-codegen` and
`umf-access` share one version. The UMF document format version (currently 0.10.0) is separate.
Earlier detail is in git history and on the GitHub Releases page.

## Unreleased

- Python gains `umf.workflow`: `inspect_workflow`, `compile_workflow` and `parse_elapsed_duration` (and
  `create_workflow_engine`) over the Rust core, with the Node and WASM result shapes. Closes #190.
- The pure workflow decision functions now reach every binding: admission, run state, guards and branches, set
  steps, effect intent, replay and retry admission, effect outcomes, wait registration and resolution (including
  the correlated profile), suppression writes and evidence assessment (13 functions). They are JSON-in/JSON-out
  functions of explicit state through `umf-core-wire::workflow_binding`, exposed as `umf.workflow`
  (`admit_workflow`, `prepare_workflow_effect`, ...), `createWorkflowEngine()` in the Node addon and the browser
  WASM package, and matching top-level Node exports. Guards are decided once when an intent or wait is prepared;
  later calls take the durable intent or registration, and the effect await window and wait registration are
  replayed from an observation or call log. The core gains `DurableIntent`, `resume_effect`, `resume_wait`,
  `EffectAwait::deadline` and `WaitRegistration::correlation_key` for this, and `workflow::duration` is public.
  Request shapes are closed and finding paths point into the request. Rust, Python, the Node addon and Chromium
  run the same 165 decision vectors (`crates/umf-core/tests/fixtures/workflow/decisions.json`).
  `prepare_intervention` stays Rust-only.
- `PreparedWorkflow.effectRevisions` is typed `list[list[str]]` in Python (it decoded as lists, not tuples).

## [0.10.15] - 2026-11-30

- The Rust crates of 0.10.14 reach crates.io. 0.10.14 was published to PyPI only: its packaged `umf-core`
  depended on the `umf-json-ld*` and `umf-oxttl` fork crates published at 0.10.11, which lack the JSON-LD
  and Turtle changes UMF builds with, and did not compile.
- New fork versions carry those changes: `umf-json-ld`, `umf-json-ld-core`, `umf-json-ld-syntax`,
  `umf-json-ld-expansion`, `umf-json-ld-compaction`, `umf-json-ld-context-processing` and
  `umf-json-ld-serialization` 0.21.5, `umf-linked-data` 0.1.3 and `umf-oxttl` 0.2.6. The published crates
  now use the crates.io `oxrdf` and `xsd-types`, as UMF's own build does, instead of `umf-oxrdf` and
  `umf-xsd-types`. `crates/umf-core/vendor/VENDOR-NOTES.md` lists every patch.
- The release publishes each fork version in `FORKS` (`scripts/registry/workspace-crates.py`) that is not yet
  on crates.io, and refuses a published fork version whose source or dependencies differ. The new
  `registry-crates` CI job packages and builds the release crates on every pull request.

## [0.10.14] - 2026-11-30

- Core 0.10.0 gains the `json` scalar family (one arbitrary JSON value, literal `{json: ...}`) and the `set`
  cardinality (distinct items, no order meaning, literal `{array: [...]}`); see CONTRACT-084.
- `umf.tables` (CONTRACT-081) maps `json` to `jsonb` and array/set Fields to `{kind:"array",element}` columns
  such as `text[]`, and adds GIN indexes, per-field btree directions and partial indexes (`where`).
- `umf-codegen` lets a host register its own extension beside `umf.tables`
  (`CodegenResources::register_host_extension`, `*_with_host` inspection, compile and verify); deployment
  configuration `independentExtensions` names host extensions that do not change the generated DDL.
- `umf.tables` adds `float8` columns, table `fillfactor`, and identity columns on tables that allow
  inserts; `umf-codegen` builds without the embedded adapters (`default-features = false`).

## [0.10.13]

- Add portable workflow declarations with exact elapsed durations, typed run
  state, effect outcomes, and correlated waits. Consumers own execution.
- Publish the Python packages, Rust release crates, and npm SDK using Trusted
  Publishing. The npm SDK includes native addons for Linux x64, Linux arm64,
  and macOS arm64.

## [0.10.12] - 2026-11-12

- `umf-access` joins the unified release line: it now has the release version and depends on
  `umf-core>=0.10.12,<0.11` (it was `0.1.0.dev10`, pinned to an older core). It will be published to PyPI
  from the release workflow together with `umf-core` and `umf-codegen`.
- Releases run from GitHub Actions only: `release.yml` tests, builds wheels, sdists, SDK and CLI archives for
  Linux x86_64, Linux aarch64 and macOS arm64, smoke tests them in fresh environments, and publishes to PyPI
  with trusted publishing. Linux aarch64 is new in this release.
- Linux SDK/CLI/wheels are built in a manylinux_2_34 container.
- `scripts/set-version.py` moves all manifests to one version; `scripts/check-release-versions.py` gained
  `--access` and `--tag`.
- The microsite is built from source by `pages.yml` and stamped with the version; the README quickstart is
  executed in CI.
- Removed process material from the tree: committed evidence, receipts, built site output, release ceremony
  workflows, test plans and build plans (all remain in git history).

## [0.10.11] - 2026-11-11

- The Rust port is complete. Rust owns Lakeview dashboard projection, bulk action coordination and the
  remaining public SDK semantics; the browser runs the same code through WebAssembly. TypeScript provides
  host wrappers over the native Node/Bun addon and the browser WASM module.
- The pack generator produces SQL DDL, ORM models and CRUD actions from supported pack inputs. Keyless tables
  report the missing key and keep their DDL.
- Smithy preserves exact numeric tokens and refuses native assembly or export when an unknown dependency
  descriptor member would be lost.
- Assets: source, CLI archives and SDK archives for macOS arm64 and Linux x86_64, `umf-core` and
  `umf-codegen` wheels and sdists on the GitHub Release (PyPI: `umf-core` and `umf-codegen` 0.10.11).
- Known issues: 144 Bun test files fail after the Rust port and are quarantined in
  `scripts/known-failures.txt`; see that file for the reasons.

## [0.10.10] - 2026-11-11

- Fixed the default `@umf/core/runtime/wasm` initializer when Node resolves the packaged WASM module to a
  local file: the Node entry reads the file and initializes WASM from its bytes.

## [0.10.9] - 2026-11-10

- First release of the Rust engine, native CLI, Python packages, Node/Bun SDK and browser WASM runtime as one
  version cohort; pack generator for SQL DDL, SQLAlchemy models and CRUD actions.

## [0.10.8] - 2026-11-03

- Core and Codegen 0.10.8 (Python wheels, SDK, CLI, source) as one coupled release.

## [0.10.7] - 2026-11-04

- The pack generator is a public API in every host: `generatePackTools(request)` in `@umf/core`,
  `umf.generate_pack_tools(request)` / `umf_codegen.generate_pack_tools(request)` in Python, and
  `umf codegen pack-tools` in the CLI. A complete `umf.pack-tools/1` request produces PostgreSQL DDL,
  SQLAlchemy models, Python CRUD operations and a source companion.
- Corrected explicit Saga registry dispatch; aligned inventory UPDATE-column grants with deployment grants.
- The Python generator packages the complete ten-resource canonical inventory and verifies its hashes at build
  time and at runtime.

## Earlier

- 0.10.0 to 0.10.6: Rust workspace, native adapters, SDK and Python support, Actions and Saga vocabularies,
  unified generated Python access. UMF 0.10.0 is the current document and core format.
- SDK 0.3 to 0.5.x: browser-compatible TypeScript library, adapters (JSON Schema, Protobuf, Avro, Arrow,
  Parquet, OpenAPI, SQL), and the documentation microsite.
