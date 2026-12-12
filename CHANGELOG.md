# Changelog

Releases are cut by pushing a tag `umf-vX.Y.Z` (see AGENTS.md). Rust, SDK, `umf-core`, `umf-codegen` and
`umf-access` share one version. The UMF document format version (currently 0.10.0) is separate.
Earlier detail is in git history and on the GitHub Releases page.

## Unreleased

- The Node/Bun package runs on Windows again, on the WASM build it already ships (`ADR-006`). No settings are needed.
  Checks are slower there, and `createPostgresqlSqlEngine` refuses with `WASM_CAPABILITY_UNAVAILABLE`. Linux and Apple
  silicon Macs keep the native addon, and a broken addon there still fails. Intel Macs are no longer supported: the
  package stops on load and says so.
- Fixed `@documentdrivendx/umf-core/loader-contract`, which failed to load in Node and Bun on every platform because
  the npm package still asked for an addon file name it does not contain.
- The WASM build now reports Rust action and record-type errors as `UmfError`, as the native addon does, and `parseAccessTemporal`
  returns an ordinary object.
- Prepared PostgreSQL migrations (`CONTRACT-081`): `umf-migration-runtime` applies an approved
  `umf.prepared-table-migrations/2` artifact without the compiler. The runtime recomputes each plan
  digest and deployment bundle digest from the RFC8785 body, refuses `umf.prepared-table-migrations/1`,
  and threads `file_digest` through so a source-applied migration can be replayed.
- `umf.transform` `0.2.0` (`CONTRACT-086`) also accepts the compiler's `role`/`layer` aliases of `stage`
  (`stage` wins, then `role`, then `layer`), top-level `tableName` (`output.tableName` wins), and
  stage-level `survivorship` (`strategy`, `partitionBy`, `orderBy` array, `rules`), kept apart from
  field-level `derivation.survivorship`; `source` gains `mode` (`snapshot`/`incremental`/`merge`) and
  `ingestion` gains `orderBy`.
- Renumbered the `umf.transform` contract from `CONTRACT-084` to `CONTRACT-086`
  (`docs/helix/02-design/contracts/CONTRACT-086-transform.md`). `CONTRACT-084` belongs to core JSON values and sets
  (#180), which claimed it first; #197 had reused the number. References in contracts, the package's `semantics` path
  and this changelog now use `CONTRACT-086`.
- Security semantics (`CONTRACT-062`): write evaluation compares typed values across states and applies the
  declared actions to ownership changes. Disclosure, query, and write comparisons use their specified work
  and text budgets. Protection functions support range buckets and Gregorian date truncation, require
  explicit decimal precision and scale, and identify the selected Fields in diagnostic reports.
  Identity transport includes the endpoint dependencies of nested associations.
  Disclosure batches may need to be split when a column has allowed values. For example, a text
  column with five allowed values of 7 to 9 characters can fit 1,052 rows in a batch.

## [0.10.18] - 2026-12-09

- Portable transactional action profiles (`umf.actions.insert/1`, `umf.actions.read/1`, `umf.actions.patch/1`,
  `umf.actions.merge/1`) and typed Rust serde IR (#204): added `CONTRACT-914`–`917`, Draft 2020-12 schemas
  (`insert`, `read`, `patch`, `merge`), backward-compatible `tx/2` & `sets/1` updates (`expect.on_unmet: report`,
  `not`/`is_null`/`not_null`/`exists` predicates, composite-key `cursor`/`last`, fixture `records`/`reads`),
  typed Rust IR in `umf_codegen::actions::ir`, extended validators/admission in `umf_codegen::actions::tx_v2`,
  and canonical conformance fixtures (`insert-and-merge`, `read-and-exists`, `json-patch`).
- `umf.transform` `0.2.0` (`CONTRACT-086`): documents and validates the members the `umf-transform` compiler
  already read through `additionalProperties`. Module scope gains optional `nodeId`, `baseTable`, `baseAlias`,
  `joins` (`table`, `alias`, `joinType`, `on`; `on` is required unless `joinType` is `CROSS`), `where`, `groupBy`,
  `columns`, `materialization` and `foreignKeys`, and `source` gains `relation`, `orderBy` and `external`. Module
  scope also gains `legacyTableSpec`, where `umf-transform migrate-tablespec` retains TableSpec `domain_type`
  annotations it cannot map to core `semanticTypes`. Element scope gains `sourceColumn` and a bare `expression`, either of which now satisfies the element
  payload's required-member rule. Additive: a `0.1.0` payload validates under `0.2.0` unless it used one of these
  names with another shape or at the other scope.

## [0.10.17] - 2026-12-08

- Declarative medallion transform and data-quality extension specs (#197): added Draft 2020-12 extension
  packages `umf.transform` `0.1.0` (`CONTRACT-086`, `spec/extensions/transform/`) and `umf.quality` `0.1.0`
  (`CONTRACT-085`, `spec/extensions/quality/`) with registry and schema validation tests, paired with the
  runtime implementation workspace in `DocumentDrivenDX/umf-transform`; cross-referenced `CONTRACT-030`
  (`umf.tablespec`) as the legacy TableSpec v1.0 bridge.
- Refreshed generated metamodel and action-plan identity digests for release qualification.

## [0.10.16] - 2026-12-08

`umf-v0.10.16` was tagged on 2026-12-08 but its release run failed and it was never published; these changes first shipped in 0.10.17.

- Transactional actions v2, bounded set effects, and transactional `emit` (#199, refs #198): added proposed
  contracts `CONTRACT-911` (`umf.actions.tx/2`), `CONTRACT-912` (`umf.actions.sets/1`), and `CONTRACT-913`
  (`umf.actions.emit/1`); additive Draft 2020-12 schemas under `spec/extensions/actions/` (`tx-v2`, `sets`,
  `emit`, `fixture-tx-v2`); language-neutral conformance fixtures under `fixtures/actions-tx/` (`submit-week`,
  `horizon-and-binding`, `sets-index-and-limits`, `emit-rollback`); portable Rust validation and reference
  conformance tests in `umf_codegen::actions::tx_v2` (compatible with `--no-default-features`); and Python
  schema/fixture validation tests (`python/tests/test_actions_tx_v2.py`).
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
  `prepare_intervention` was Rust-only at this point; the follow-ups below expose it.
- `PreparedWorkflow.effectRevisions` is typed `list[list[str]]` in Python (it decoded as lists, not tuples).
- Follow-ups to the decision-function bindings (all within the unreleased surface; none of it has shipped in a release):
  - Run-state workflows: findings for run-state values at effect and wait steps now point into the request's `record`
    member (`/record/attempts`, `/current/record/attempts`), not at a `/runState/...` path that does not exist in the
    request. `record` is documented as the merged snapshot for such workflows.
  - `observeWorkflowEffect` now takes and verifies the intent's `enrollment` (a different version or digest is a `PIN`
    finding); the member is required, so existing callers add it. The core's `resume_effect` takes the enrollment too.
  - A resumed wait refuses a stored key whose type differs from the declared event `keyType` (`KEY` at
    `/registration/key`) instead of never matching.
  - Digest names: an enrollment pins the source digest, named `sourceDigest` in pins and in `retainedVersions`, which
    carry no other digest. `definitionDigest` keeps the one meaning it had in released versions: the lowered digest in
    compile results (also returned as `loweredDigest`, the unambiguous spelling) and in evidence. A pin that carries
    `definitionDigest` is a `REQUEST` finding that says so, and a pin built from compile's lowered digest is a `PIN`
    finding. Compatibility: this follow-up changes only members that had not shipped in a release (the enrollment pin
    and retained-version digest members, and the functions and record shapes below); compile results and evidence
    keep every released member and value. Consumers of an earlier unreleased build must rename a stored pin's
    `definitionDigest` to `sourceDigest` (the value is the same).
  - Durable records carry `format` (`umf.workflow.intent/1`, `umf.workflow.wait-registration/1`,
    `umf.workflow.intervention/1`) and an integrity `digest`; `prepareWorkflowEffect` returns the intent as `durable`
    (the flat members remain), and `compareWorkflowEffect`'s `original` and `resolveWorkflowWait`'s `registration`
    now require both (`FORMAT` and `INTEGRITY` findings; `compareWorkflowEffect` and `compareWorkflowIntervention` decode the stored `original` first). Records stored from the earlier unreleased build lack them
    and are refused: re-prepare the intent or registration.
  - New functions in every binding: `prepareWorkflowIntervention` and `compareWorkflowIntervention` (operator cancel
    and queued-only repin, with the target version passed as source text, and idempotent replay versus conflict) and
    `checkWorkflowEffectOutcome` (type-check a reported outcome, including an unawaited effect's). Compile results gain
    `steps` (kind, ordinary successors, exit disposition) so hosts need not parse `loweredSource`.
  - An `acceptance` observation under an `accepted`-mode effect is a finding at `/observations/N/kind`; `EVENT_ID` names
    the event (`/calls/N/events/M/id`); `initialWorkflowRunState` rejects any request member. The guide documents
    sending only the latest wait call instead of the whole log.
  - `checkWorkflowEffectOutcome` refuses the engine-timeout outcome like `observeWorkflowEffect` (`OUTCOME` at `/outcome`); a cancel for a
    definition that does not declare it is an `INTERVENTION` finding at `/target` (it was at the request root). Python's
    `WorkflowEnrollment.sourceDigest` is required, as in both `.d.ts` files.
  - Rust API, breaking for crate users: `EffectInvocation::outcome_destination` is now private; a host-reported outcome goes through
    `reported_destination`, which refuses the engine timeout. The public field `Enrollment.definition_digest` is renamed `source_digest` (struct literals and field reads must change), and
    a pin carrying the lowered digest is a `PIN` finding that says so.
  - The Chromium vectors (`bun scripts/workflow-browser.ts`) run only in the nightly `Browser suites` step of CI, not on
    pull requests; run them locally when a change touches the workflow bindings.
  - New required members, for callers of #193's build: `observeWorkflowEffect` `enrollment`, `original.format`/`digest` on
    `compareWorkflowEffect`, `registration.format`/`digest` on `resolveWorkflowWait`, and an empty `initialWorkflowRunState` request.
  - The shared vectors grow from 165 to 239 decision vectors (the file has 247 cases including 8 compile checks; this
    follow-up adds 15 net, some replacing renamed ones), including `integer-key.json`; the duplicate
    `interface WaitEvent` in both `index.d.ts` files is merged.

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
