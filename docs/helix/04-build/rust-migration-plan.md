---
ddx:
  id: umf.plan.rust-migration
  type: implementation-plan
  activity: build
  authoring:
    home: repo
  links:
    - id: umf.prd
      kind: informed_by
    - id: umf.cross-cutting-requirements
      kind: informed_by
    - id: umf.architecture
      kind: informed_by
    - id: ADR-006
      kind: informed_by
    - id: ADR-004
      kind: references
    - id: ADR-005
      kind: references
    - id: CONTRACT-080
      kind: references
    - id: TP-001
      kind: informed_by
    - id: umf.implementation-plan
      kind: references
---

# Shared Rust implementation and V8 removal plan

## Scope

Move UMF-owned shared executable semantics to Rust. Deliver one Rust engine as a
native CLI, Python bindings, Node/Bun bindings and browser WASM. First remove V8
from the complete Python generator operation surface; then finish the broader
single-source migration. Neither milestone implies new native semantic support.
The owner authorizes the compiler-free generated ORM G0–G4 slices and required
R3/R6 closure. Unrelated wider Rust migration and publication retain separate scope.

Governing artifacts: [ADR-006](../02-design/adr/ADR-006-shared-rust-implementation.md),
[PRD](../01-frame/prd.md), [cross-cutting requirements](../01-frame/cross-cutting-requirements.md),
[architecture](../02-design/architecture.md), [TP-001](../03-test/test-plan.md),
CONTRACT-001 through CONTRACT-011 (fidelity and native boundaries), ADR-004
(stdlib generated access), ADR-005 / CONTRACT-080 / TD-091 / STP-091 (metamodel
authority), CONTRACT-067 through CONTRACT-075 (existing compiler/access boundaries),
CONTRACT-079 (unified access), and CONTRACT-081 (table lifecycle). Before porting a family, read its current
contract, design, tests and execution record, including amendments. Older
implementation-plan evidence remains scoped to the artifacts it actually tested.

### Migration baseline and current status

The table records the 2026-10-21 planning baseline. The current checkout has
Rust test and binding source fragments but no first-party Cargo manifest under
`crates/` or `bindings/`; they do not establish a buildable shared engine.
`umf_codegen` still declares MiniRacer. Build and generated executor now have
separate Python distribution manifests. The [installed PostgreSQL 18.6 join
packet](evidence/generated-required-inner-join-v8-runtime20-pg18-20261110/README.md)
qualifies one compiler-free required inner join per read at its recorded versions.
It does not close the general compiler-free, V8 removal or Rust ownership gates.

| Surface | Current implementation / evidence | Migration obligation |
| --- | --- | --- |
| `python/umf_codegen` | `mini-racer==0.14.1`; `_embedded.py` loads `_assets/generator.js.gz` and verifies its manifest/V8 version | Replace all five dispatch operations: generation, deployment compilation/verification, migration compilation/verification; preserve generate/check writer behavior |
| `scripts/codegen/entry.ts`, `scripts/build-codegen.ts` | Bundles `src/access`, `src/table-deployment`, `src/table-migration` and transitive imports | Census the actual dependency closure; deleting only the generation entry leaves embedded behavior behind |
| `python/src/umf` | Pydantic shapes, jsonschema, ruamel.yaml, generated resources, Python constraint/literal kernels; no declared V8 dependency | Keep public Python ergonomics; replace shared semantic execution with Rust, remove duplicate kernels after parity |
| `python/umf_access` | Python DSL, build/codecs/native sessions and unified binding; ordinary native preparation reaches codegen verification and Weft | Separate build/authoring compiler closure from generated execution; remove runtime source-recompilation/thread/compiler dependencies without weakening live native guards |
| `src/{model,validation,registry,core-ideals,extensions}` | TypeScript engine, generated model data, supplied trusted callbacks | Rust core and explicit trusted capability boundary |
| `src/{access,compilation,table-deployment,table-migration,domain-packs}` | Portable generation, admission, IR, emission, hashing, planning and pack tooling | Rust-owned portable algorithms and Rust CLI; preserve Weft SQL ownership |
| `src/{adapters,projections}` | Broad native profiles, browser WASM integrations and JS dependency behavior | Per-family port and independent native replay; no generic parser substitution claim |
| `scripts/metamodel`, generated reference consumers | Authored metamodel compilation, deterministic generated artifacts and static/browser consumers | Rust model compiler; same inert authority; UI stays host code, shared model/reference computation moves |

The historical Praxis P1 Python generator run recorded 16 original cases,
writer/integrity controls and hosted Linux/macOS checks.
It explicitly qualifies a historical client-generator cohort, not the successor
deployment compiler. Re-run current operation coverage; do not promote those
results to Rust evidence. [Metamodel cutover](metamodel-authority-plan.md) and
[unified Python access](evidence/unified-python-access.md) are current integration
inputs. Reconcile their actual source state at R0 rather than replay retired core
versions as supported APIs. Historical fixtures remain usable as inert controls.

## Shared constraints

1. Preserve every unknown extension, native token, absence/null distinction,
   qualified identity and original source archive. Never gain semantic completeness
   just because a new implementation accepts a value. Keep strict/report residuals,
   unsafe-edit guards, exact version selection and copied-result isolation.
2. ADR-005 remains authority: one authored metamodel, deterministic derived schemas,
   shapes, constraints and domain policy. Rust adds no separate core rule tables.
   Replace the compiler and interpreters without changing their authority direction.
3. Separate ordinary envelope numeric admission from exact NativeJson tokens and
   typed integer/decimal/UUID/128-bit carriers. Do not route through binary64 or
   generic host-object serialization before exact admission. Preserve canonical
   bytes, hash preimages, array/member order and diagnostic ordering where contracted.
4. Match contracted text units and Unicode behavior. Rust UTF-8 strings, JavaScript
   UTF-16 strings and Python strings differ; test supplementary characters and lone
   surrogates. A naive Rust String/JSON conversion must not replace lossless code-unit
   transport. Choose an explicit lossless representation or version a documented
   refusal only through a reviewed contract change. Preserve YAML duplicate-key,
   alias/tag, scalar-profile and numeric-token rules; YAML library choice is a spike.
5. Registries accept separately installed trusted validators and explicit resources.
   Documents cannot load code or fetch references. Callback dispatch, exceptions,
   reentrancy and exact original source context must survive bindings. Expose missing
   capabilities as incomplete/refusal, never success by skipping validation.
6. The Rust library owns no ambient filesystem, network, process, clock or database
   state. CLI and host capabilities provide I/O. Weft owns SQL semantics; Truss,
   Ashlar and TableSpec retain their execution/storage/authorization responsibilities.
7. Python wheel and CLI execution require no JavaScript engine or subprocess.
   Generated Python clients remain stdlib-only and import neither the Rust extension
   nor `umf_codegen`. Boundary glue can remain Python/TS; semantic forks cannot.
8. Each claimed native/version/browser subset requires fresh execution against the
   migrated source. Retain expected refusals, disagreements, unimplemented profiles
   and temporal HELD qualification. Rust does not expand acceptance by itself.

## Implementation slices

| Slice | Area / governing authority | Depends on | Reviewable result and validation gate |
| --- | --- | --- | --- |
| R0 | Baseline and boundary map; ADR-006, architecture, TP-001 | None | Machine-readable public operation/export/dependency census across TS/Python, generated CLI commands and active tool algorithms; classify every module and upstream dependency. Freeze current positive/negative vectors, all five codegen operations, exact bytes/hashes and native evidence identities. Establish proposed boundary checker before semantic ports. |
| R1 | Representation and binding spike; CONTRACT-001/080, ADR-004/006 | R0 | Minimal Rust native/Python/Node/Bun/browser vertical slice: exact source admission, one model validation and one deterministic generated result through all frontends. Freeze replacement library/CLI contracts and per-slice test allocations. Exercise unknowns, Unicode, numerics, callback errors, cancellation and installed packages. Select/pin tools, supported platforms and ABI; record rejected options. No broad rewrite until this passes. |
| R2 | Core model/compiler/kernel; ADR-005, CONTRACT-080, TD-091, STP-091 | R1 | Rust metamodel compiler, structural admission, exact literal/constraint kernels, serialization, registry, copying and diagnostics. Self-validation and byte-identical regeneration; frozen vectors, rule mutations and Rust/Python/Node/Bun/Chromium parity. Installed `umf-core` compatibility, including consumer-supplied extensions. |
| R3 | Generators and portable plans; CONTRACT-067/068/079/081 | R2 | Rust current access/API-description generator, compiler IR/emission/bundle hashing and deployment/migration compiler/verifier closure; define generated-execution ABI and compiler-free artifact provenance with Weft. All five embedded operations match frozen outputs/refusals; unchanged generated clients type-check under pinned mypy/pyright/ty and run table/ontology calls. Writer fault/path/drift/atomicity checks pass. |
| R4 | V8-free Python and native CLI cutover; ADR-006, TP-001 | R3 | Installed native wheels for `umf-core` and `umf-codegen`, preserving names/public functions and CLI generate/check behavior; Rust CLI exposes qualified portable operations and verifiers. Remove MiniRacer, embedded JS payload/runtime loading, obsolete V8 package/build paths and transitive engine dependencies. Fresh offline runtime tests with JS runtimes unavailable; inspect wheel dependency and binary closure. Milestone A below. |
| R5 | Remaining shared operations; CONTRACT-001–011 and each current family contract/test plan | R2; R4 before broad cutover | Port model operations, core ideals, extensions/actions/security, domain-pack algorithms, adapters and projections in bounded dependency order. For each family: fixtures, loss reports, unknown guards, both recovery directions, independent native oracles, browser/native/wrapper parity and removal of old semantic implementation. Each family is separately reviewable; unresolved families stay visible in the census. |
| R6 | Python access and consumer bridges; ADR-004, CONTRACT-067–075/079, current consumer contracts | R3; relevant R5 families | Move remaining UMF-owned shared request/codec/planner/checking algorithms into Rust. Thin Python drivers/session/async/transport glue retains host ownership; generated client stays stdlib-only. Ordinary generated execution excludes compiler/generator linkage and remote fallbacks, including bulk and lifecycle verification. Replay genuine installed native PostgreSQL/Weft/Truss/Ashlar/TableSpec integrations for changed paths, including cancellation, transactions, authorization and exact results. Preserve unrelated held/unsupported scopes. |
| R7 | Default JS/browser and tooling retirement; ADR-005/006, CONTRACT-077/080 | R5, R6 | Node and Bun default to the qualified Rust binding; browser defaults to same Rust engine in WASM. Port remaining shared metamodel/reference/pack/build computation, keep UI and test harness glue. Complete export/module/dependency retirement census, no shipped fallback engine, no duplicated semantic kernels. Consumer and browser journeys pass with packaged artifacts. |
| R8 | Integrated qualification and release preparation; TP-001 | R4–R7 | Full regression and required native corpus from one captured source cohort, clean builds, installed wheels/npm/CLI/WASM, current docs/reference/examples/notices and independent review. Produce release artifacts and hashes; actual publication/deployment requires separate authorization. Milestone B below. |

R0's proposed single migration command is `bun run check:rust-boundaries`, to be
implemented and wired locally, in pre-commit and CI before R2. It extends the
existing `check:access-boundaries`, `check:core-authority` and
`check:unified-client-boundaries` checks; it is not an existing passing command.
It checks the Cargo dependency graph and cross-language imports, core-to-host
cycles/private access, forbidden JS engines/subprocess fallbacks, generated
provenance and obsolete kernel imports. Include allowed and forbidden import
controls. Existing violations need individual dispositions; blanket exclusions of
all Python, adapters or fixtures cannot close the census. Semantic review still
checks for rule duplication, unsafe conversions and consumer authority bypass.

R5 ordering: representation-only adapters and their dependencies first; JSON
Schema validation before its projections; Protobuf descriptor/source boundaries
before JSON Schema-to-Protobuf; Avro before its projections; GraphQL before input
projection; OpenAPI after schema/resource resolution. Then proceed through the
remaining adapter graph. R0 must enumerate every exported operation, including
unexported algorithms reached by active scripts; these examples do not limit scope.

## Validation plan

Use three independent comparisons: contract-derived frozen expected vectors,
old/new differential results, and native oracles. Differential equality alone can
preserve an old bug. Classify every mismatch as a Rust defect, an intentional
versioned correction, or an unresolved dependency/capability; never regenerate
expected results to hide it. New interpretation beyond the old profile requires
its own qualification and support statement.

- Native Rust unit/integration tests and WASM-target compilation; retain Bun
  regression and strict TypeScript checks for wrappers/clients/UI. Real Chromium
  executes the distributed WASM artifact without host globals or external requests.
- Core tests cover invalid structure before semantics, unknown fields/opcodes,
  empty/untaken program branches, original-source callbacks, duplicate keys,
  safe integer boundaries, exact decimal tokens, negative zero, non-finite values,
  UUID/128-bit, Unicode/code-unit limits, hostile JS getters/prototypes and
  Python custom containers. Validate before host conversions can erase evidence.
- Preserve error codes, paths, ordered diagnostics, `valid`/`complete`, residuals,
  source recovery and returned copy behavior. Freeze canonicalization, generated
  file bytes and receipt/digest preimages. Version any intentional byte change and
  replay downstream verifiers instead of silently reusing old receipt identities.
- Exercise installed packages, sdist-to-wheel builds, missing/incorrect native
  binary diagnostics, no-install-time downloads and offline runtime operation.
  A wheel install from a prepared wheelhouse must not need a Rust toolchain;
  source builds may require a pinned Rust build toolchain, never a JS engine.
- Preserve current API names, Pydantic-compatible surfaces where still supported,
  typing/stubs, generator CLI exit codes, non-writing check mode, writer recovery,
  deadlines, capacity errors and no partial successful output. Memory safety alone
  does not replace MiniRacer's hard deadline/memory isolation. Prove deterministic
  work budgets plus cooperative cancellation; use a bounded Rust worker process
  where hard termination is needed. No unsafe thread termination.
- Native qualification follows each current family contract. Include both
  native→UMF→native and ideal→native→ideal where applicable, without giving a
  target-only reimport hidden source metadata. Rust-backed engines and JS WASM
  builds must not serve as their own independent native oracle.
- Capture exact Rust/tool/dependency/runtime/OS/architecture versions and source
  hashes. Measure artifact size, cold start, throughput, peak memory and per-call
  binding overhead on the same workload. Budgets remain unknown until R0/R1;
  do not promise performance or a universal platform matrix in advance.

### Milestone A: Python packages have no V8 requirement

All active Python package imports, public operations and CLI entrypoints work
without a JS engine, including all five `umf_codegen` dispatch operations. New
wheels contain neither MiniRacer nor embedded generator JS; dependency/binary
inspection and clean installed execution confirm that. Generated clients remain
stdlib-only. Rust CLI runs its qualified operations on a machine/container without
Python, Node or Bun. R4 may finish before the adapter migration; it does not
establish that all of UMF is single-sourced in Rust.

### Milestone B: shared executable semantics are Rust-owned

Every active algorithm in the R0 census has a Rust owner, generated-data owner or
explicit thin host boundary. No active TS/Python semantic implementation or JS
engine fallback remains. The native CLI, Python, Node, Bun and real browser expose
their declared qualified operation matrix from the same Rust source/model cohort.
All retained differences are explicit host capabilities, rather than undeclared
loss of an existing operation. Every required migration slice and regression gate
passes; consumer execution qualifications remain separate and truthful.

## Risks and rollbacks

| Risk | Response and gate | Rollback |
| --- | --- | --- |
| JS-centric libraries have no proven Rust equivalent | R0 dependency dispositions and R1 feasibility probes; specifically Ajv/yaml, GraphQL.js, avsc, TypeSpec, N3, patched jsonld, SHACL, Arrow and native/WASM parsers. Preserve dialect, regex, URI, rounding and patch-specific behavior. R5 cannot close with an omitted family. | Keep that family on the prior qualified distribution until a replacement passes; do not claim Milestone B. |
| Pure Rust CLI conflicts with upstream compiler dependencies | Qualify the default CLI engine without language runtimes. Inventory optional compiler capabilities such as Go-based Protobuf WASM and JS TypeSpec. A Rust host of a non-Rust compiler is an explicit external capability, not proof of a fully Rust implementation. Replace required JS paths; unresolved complete compiler parity is a named blocker. | Retain prior version as a separate historical tool; no hidden JS launch or “complete native CLI” claim. |
| New parser or numeric model changes acceptance/hash meaning | Frozen lexical/semantic vectors, independent parser/oracle checks and exact preimages before cutover. Host admission rejects unsafe conversion. | Revert the family/package release together with matching data/resources; never rewrite user documents automatically. |
| Callback, async or driver behavior crosses ownership | Capability APIs and driver/thread affinity; cancellation/commit/rollback/reentrancy tests in R1/R6. Rust core cannot authenticate callers or touch engine storage. | Revert the complete bridge cohort; preserve durable state and original receipt formats. |
| ABI/platform/load behavior breaks installed users | R1 selects a real wheel/npm/CLI target matrix from consumer needs. PyO3 limited-ABI choice, free-threaded builds, PyPy, Linux libc and Windows are explicit qualifications. | Keep prior package pins available; unsupported native targets fail clearly with no JS fallback. |
| Browser loading alters synchronous APIs or safety limits | Test WASM initialization, workers/bundlers, byte/code-unit transport and hard budget enforcement. Freeze explicit initialization or an API version change before rollout. | Revert the JS/WASM release cohort; keep one engine owner per published version. |
| Port deletes source evidence or licenses | Separate inert historical archives from distribution inputs; regenerate dependency notices and license inventory. | Restore immutable evidence; no renaming old results as Rust qualification. |

Candidate tooling, verified against official documentation on 2026-10-21:
[PyO3 distribution](https://pyo3.rs/v0.29.3/building-and-distribution.html) and
[maturin bindings](https://www.maturin.rs/bindings.html) for Python;
[napi-rs compatibility](https://napi.rs/docs/more/support-compatibility) for native
Node/Bun; [wasm-bindgen string transport](https://wasm-bindgen.github.io/wasm-bindgen/reference/types/string.html)
for browser bindings. These document mechanisms, not UMF qualification. In
particular, upstream napi-rs Bun testing does not establish blocking Bun support;
UMF must test it independently. UTF-8/UTF-16 conversion needs explicit treatment.
Do not pin tool versions from these links without executing R1.

## Execution contract

Execute R0–R8 only after implementation authorization, in dependency order, through
their gates. Scope includes ordinary debugging and relevant canonical documentation;
publication, production deployment, external messages and consumer-repository
semantic changes are separately authorized. One plan is sufficient; no tracker or
parallel agents are selected for this work.

Comparable token/throughput evidence is unavailable; total migration cost and
elapsed time are unknown. The first execution authorization should cover R0/R1
as a measured probe, with a provisional 50,000-total-token planning ceiling for
that probe including review and verification. This is a proposed accounting limit,
not a runtime-enforced budget. Record available usage at the existing slice
checkpoints; if metering is unavailable say so. Estimate the remainder from that
probe before undertaking R2–R8; do not silently increase a spending limit or weaken
gates. No dates, speedup or package-size promises are made.

## Continuation evidence

Planning baseline: R0–R8 are unexecuted. Inspected manifests, the embedded bridge,
public barrels, source families and existing governed evidence; no Rust code,
packaging or support changes have been made. No migration tests have been run.
Binding tools, platform matrix, complete dependency closure and performance/work
budgets remain provisional. Next action after implementation authorization: R0
census/baseline and boundary scaffolding, followed by the R1 vertical slice.
On interruption, update this section with completed slices, exact evidence,
remaining work and blockers; reconcile it with the working diff on resume.

## Exit criteria

Plan readiness requires coherent authority, bounded ordered slices, explicit
open decisions and attached validation. It does not require pretending that an
unrun spike established feasibility. R1 must freeze exact binding interfaces and
platforms, and R0 must produce the complete operation/dependency matrix before
broader execution is ready.

Implementation completion requires Milestones A and B, passing R0–R8 gates,
closed retirement census, fresh source-bound native/browser/installed evidence,
updated consumer-facing documentation and review. Release publication and native
claims outside the tested matrix remain separate. No incomplete adapter or
consumer gate is closed by the language migration.

## Generated ORM delivery slices

This scope implements PRD FR-52–FR-56 and ADR-004/006 with CONTRACT-067/071/072/079/081.
It removes the current implementation's runtime compiler dependency. That
dependency is not a design requirement; moving it to Rust or Workers would not
satisfy the target. Compilation of UMF first available at runtime may be an
explicitly selected, separately admitted authoring capability. Implementing an
upload service is not a prerequisite for these generated ORM slices.

| Slice | Depends on | Work and completion evidence |
| --- | --- | --- |
| G0: execution contract | Current API/profile census | Freeze successor generated artifact/runtime ABI, supported expression algebra, trusted provenance, native guard inventory and dependency boundaries with Weft. Preserve all supported composable query behavior and wire identity; no mandatory captured query list. |
| G1: generation | G0; R3 closure; Weft generated-execution emitter | Emit API/client plus target execution companions, exact codecs and bindings; deterministic source/profile/hash fixtures and independent semantic vectors. |
| G2: compiler-free native executor | G1 | Replace runtime Weft imports, codegen source verification, thread-bound preparation and bulk compiler exception with generated machinery and trusted provenance checks. Preserve live session/head/policy/receipt/transaction behavior and caller-owned scopes. |
| G3: absence and semantic qualification | G2 | Install only runtime closure; compilers/embedded compiler engines/services unavailable. Execute composed reads, joins, predicates, aggregates, search, actions, batches, paging/Relay and recovery within every claimed algebra. Compare against build-time compiler and independent native expectations. |
| G4: host profiles | G3; each host's own prerequisites | Qualify local macOS and Linux, Databricks Apps and Workers independently through Batten's universal interface. Prove identity, cancellation, pooling, exact values and ownership on real selected services; missing evidence blocks only that support claim. |

Before G1 source work, G0 must settle exact schema/package/ABI names and map the
existing positive/refusal corpus to the generated algebra. These are design inputs,
not permission to discard unsupported current functionality. R6 cannot close until
G3 passes. R8 release inventories compiler-free deployment and separate tooling.
Full UMF Rust migration is not a prerequisite for the bounded generated-table
slice once its required generation and verification closure is qualified.

### Proposed next generated connection slice

After the qualified generated primary-Key batch and request-snapshot profile,
the next G1–G3 family is an additive, **provisional** generated connection
candidate (`weft.generated-read-algebra/5`). The current issued `/4` schema,
executor admission and native receipts remain unchanged. Weft's Rust owner
has issued a candidate closed schema for total C-ascending text-Key order,
keyset-after and prior-presence fragments, exact Key codec, native output
metadata and bounded server-side SQL. Its [local issuer SQL receipt](../../../../weft/docs/helix/04-build/evidence/generated-connection-v5-20261104/README.md)
covers the two templates on PostgreSQL 18.6; that path is a cross-repository
reference, not a native UMF consumer qualification. No Python runtime SQL
lowerer, offset page or legacy page-next-token conversion can fill a missing
fragment.

The candidate runs in the existing Host-selected request snapshot. For
`first=n`, native execution may fetch at most `n+1` authorized rows to prove
next-page presence; every fetched row, including lookahead, is within the
issuer's server-side byte guard. A separate issuer-owned prior-presence probe
establishes the previous-page flag in that same data view. For `first=0`,
execute the bounded next and prior probes, return no edges and report both
flags honestly. UMF authenticates one opaque cursor per returned edge, binding
app/API, actor authority, operation, arguments, order, source and the exact
last-edge position. A later GraphQL operation opens a new snapshot and may see
changes; no cross-page snapshot guarantee is implied. Missing or unsupported
order/cursor semantics refuse before effects. Only after differential Rust,
native PostgreSQL, Host and Lintel/Relay evidence may the selected capability
`connection.forward=edge-cursor-1` be advertised. CONTRACT-907 records the
separate typed cursor-scope and pre-lease timing join: Lintel currently opens
the two-lease selected session before field resolvers receive `after`, so an
invalid-token zero-lease claim needs a reviewed preplanning or lazy-opening
step. The existing `Query.page`
method and its supported forms remain part of full ORM qualification, not
automatically satisfied by this first Relay family.

### Bounded ordinary generated page delivery

CONTRACT-071/072 and the current DSL expose a capture-time
`Query.page(*, size:int, after:Param[K | None], snapshot=False)`; generated
catalog functions accept `Continuation[K] | None` and return typed
`Page[R, K](items, next_after)`. CONTRACT-079's earlier transport sketch uses
`next_cursor`; that cohort is not a translation rule for the current typed
catalog continuation. The generated ordinary client now implements the bounded
`/6` `.page()` terminal described in CONTRACT-907. Earlier profiles retain
their refusal; the explicit `/6` evidence below does not promote other shapes.

The bounded slice uses a closed
`weft.generated-read-algebra/6` schema with a per-root
`weft.generated-ordinary-page/1` descriptor, separate page call/result
envelopes and executor ABI minor 6; `/5` stays byte-stable. This profile is one
native Record with a required string primary Key, C-ascending order and no
join. Weft issues closed Keyset/server-guard templates, exact Key/sort outputs
and codecs, and the bounded page-size slot. UMF build inventories those bytes;
the pure executor validates and binds; the native owner retains live head,
policy, principal and result checks. The ordinary generated method returns
`Terminal[Page[R,K]]`, consumed by `client.run`, while the generated catalog
function returns `Page` directly. The materializer checks the complete sort
value against the generated Key DTO and preserves the `Continuation` fields,
including this PostgreSQL profile's `owner_cursor=None` and empty snapshot
vector. PostgreSQL `snapshot=True` continues to refuse before effects. This
slice does not complete mixed ordering,
null/missing placement, multi-Key ties, joins or target-specific snapshots.
The latter remain required preservation gates, not conversions from `/5`
Relay edge cursors or finite captured query functions. The current declared
page size is compiled into its variant; its PostgreSQL stream override is an
issued owner parameter included in continuation identity. The proposed new
PostgreSQL profile must likewise bind exact requested size into issued
non-continuation inputs and continuation identity, refusing changed size before
page data SQL. Exact-full-page results currently retain a continuation even
when the following page may be empty; preserve that behavior pending a
differential owner review. Delta's size/identity and snapshot forms require
separate qualification.

Delivery splits into (1) Weft Rust issuer and closed `/6` schema with positive
single-Key and explicit unsupported-root fixtures; (2) UMF build inventory,
pure executor admission/binding and installed-package absence checks; and
(3) native PostgreSQL guarded execution plus generated client `Terminal`,
`Page` and `Continuation` materialization. Differential tests against the
current PostgreSQL catalog owner cover first/next/exact-full/empty pages,
changed size and inputs, hidden Key projection, deleted anchor, oversized row
and live role/head refusal. Other unsupported target/order/join forms continue
to refuse; installed head-drift qualification remains open.

Sol accepted the [installed Page6 candidate packet](evidence/generated-ordinary-page-v6-installed-candidate-20261105/README.md)
on 2026-11-05 after checking all 229 evidence hashes, six distribution hashes
and 96 source member hashes. Its unpublished runtime dev16, executor a8 and
build dev26 candidates qualify the listed local PostgreSQL 18.6 SDK lifecycle,
inherited reads, exact scalar/OID and varchar(32) behavior, visible/lookahead
8.5 MB refusals, membership and settings drift, cancellation and C-collation
drift. The offline nine-package runtime has no compiler imports or assets;
71 pure, 24 native/client and 18 build tests plus mypy/Pyright pass. The owned
cluster was stopped and removed. The packet retains its original awaiting-review
status as historical capture; this paragraph records the subsequent review.
Exact wheel hashes and source/receipt provenance remain in the packet and
compatibility profile. This is task-local receipt trust and bounded Page6,
with `/5` admission compatibility only; no Batten/Lintel provider integration,
installed head-drift success, cross-page snapshots, deployment or full ORM
acceptance is inferred.

### Next bounded generated slice: one artifact for ordinary Page and Relay connection

The [Weft7 issuer packet](../../../../weft/docs/helix/04-build/evidence/generated-coexistence-v7-20261105/README.md)
now passes independent source/schema and installed-compiler review, including
20 Rust tests and byte-stable standalone `/5` and `/6` output. The
[UMF7 package packet](evidence/generated-ordinary-page-v7-package-candidate-20261105/README.md)
also passes independent packaging/build review for runtime dev17, executor a9,
build dev27, codegen a8 and Weft .66. Its six distribution hashes, source
payloads, offline compiler-free runtime closure and typed SDK checks are pinned
in that packet. The current compatibility profile records `PACKAGING_ONLY`;
the earlier Page6 native evidence remains historical.

Lintel's [API4 follow-up](../../../../lintel/docs/helix/04-build/evidence/lintel-api4-combined-v7-ex9-recheck-20261105/README.md)
reproduces its genuine one-Field prepared artifact with the updated executor
a9 wheel; its runtime a5 and build a4 candidates preserve API3's strict `/5`
path and label API4 as `/7`. These are source, packaging and build/runtime
mechanics checkpoints, not installed native Host acceptance. The richer
Note/Task source is now installed in a separate task-owned PostgreSQL 18.6
fixture for the forthcoming SDK/Host/API4 proof. G1–G4 and the full ORM remain
open.

After `/6` passes its artifact review, pure verifier, typed SDK and native
PostgreSQL gates, prepare a new additive algebra profile (provisionally `/7`,
executor ABI 1.7 until Weft and UMF agree). One verified source, target binding,
generated manifest, inventory and trusted receipt must carry both the `/5`
forward-connection and `/6` ordinary-Page descriptors for each eligible root.
The frozen profiles and their evidence remain unchanged. Independently
installed artifacts have no qualified same-application Host composition yet.

Build from the admitted `/4` root and issue both existing semantic payloads;
do not reinterpret a Page continuation as a Relay edge cursor or promote an
unsupported root. The new closed schema validates each descriptor and its
support/refusal branch independently, then joins their Record, Key, Field,
source and physical mapping identities. The `/5` forward descriptor currently
has template digests but no complete-root digest. The `/6` Page's
`continuation.fixed.issuedProgramDigest` is the sole current root-digest
feedback slot. Compute the combined digest over the canonical complete root
with only that slot omitted, including the entire forward descriptor and its
template digests. Issuer and verifier must use the same preimage and reject a
mismatch before a native lease. If another root-digest slot is later added,
version its normalization to omit both feedback slots. Recomputing the digest
changes descriptor bytes; this reuses semantic payloads, not `/6` bytes.
Inventory hashes, algebra-file SHA-256, manifest and trusted receipt cover the
complete combined bytes.

Reuse the typed ordinary Page call/`Page`/`Continuation` and the distinct
forward-connection call/edge result and cursor APIs. Runtime binds only issued
fragments, without source or SQL compilation. The decisive qualification uses
one installed compiler-free package and one Host over PostgreSQL 18: ordinary
SDK initial/next/exhausted Pages and a new Lintel prepared API `/4`
`first=0`/interior Relay
connections on the same source/artifact, a mixed Note/Task/Node GraphQL
operation on the Relay path, noninterchangeable
tokens, live actor/policy/head checks, exact scalar outputs, byte bounds and
closed leases. Browser and Workerd claims require separate real replays. This
adds coexistence, not ordering, joins, snapshots or broader ORM support.

The Page call is a standalone statement operation through public `Host.invoke`,
outside the Lintel selected request snapshot. The current typed
`GeneratedOrdinaryPageCall` has no public Host mapping, while Batten's current
ordinary route accepts `GeneratedReadCallV2` only. UMF must issue a closed,
versioned serialization and parser for the existing Page call and position
DTOs; Batten adds a disjoint Page route, checks operation/root pins, and
delegates to `execute_ordinary_page` under normal Host authority/deadline and
response custody. The generated SDK client uses that Host callback and retains
its typed `Page` materializer. A direct native SDK call alone cannot qualify
same-Host coexistence. The Relay connection and Node batch continue using
their held request snapshot, and Page remains refused in that scope.

The public seam is specified in CONTRACT-907's combined-profile Page transport
section. In `umf_access_generated_executor/_ordinary_page.py`, add the closed
call/position mapping codec using the existing `_values.py` Boolean wire and
tagged-literal rules, with conservative preflight before serialization or
copying. Preserve Page `/6`'s inventory-bound distinct projection with no
eight-Field cap, and its separate 1 MiB non-position call and 128 KiB position
logical budgets. The 2 MiB wire envelope is only transport headroom for those
two budgets plus bounded syntax. Expose eligible `(rootId,module,record)`
metadata and a pure result validator from the verified executor package; the
validator must freshly prepare from the verified executor and call rather than
trust a constructible `PreparedOrdinaryPage` argument. Extend profile gates for
`/7` without accepting `/6` Relay or changing frozen outputs. In
`umf_access/unified/generated_binding.py`, admit the combined profile to the
existing `ordinary_page_identity` and `execute_ordinary_page` methods, retaining
their native guards. In `generated_client.py`, send `.to_mapping()` for `/7`
Page terminals through the supplied Host callback; `/6` direct typed callbacks
retain their accepted behavior. `generated_page.py` continues to materialize
the existing result frame and typed continuation. Unit checks cover codec
round-trip with more than eight issued Fields and near each separate `/6`
logical budget, malformed/budget refusal, unchanged `/5` and `/6` profile
behavior, token crossing, and independently bad Page result pins. Installed
native proof then uses one `/7` source/artifact/native binding for both Page
and Relay through one public Host, with statement Page scopes and separate
held Relay request-snapshot scopes. Lintel prepared API `/3` and its strict
`generatedConnections[].profile.readProfile=/5` metadata cannot admit the
combined `/7` artifact. The new API `/4` must carry exact `/7` metadata and a
new API digest while preserving `/3` bytes; its authored exposure `/3` may
remain unchanged because it carries no Weft profile. Lintel runtime and build
qualify this additional version separately, with the same Relay port behavior.

The reviewed [installed `/7` native Page packet](evidence/generated-ordinary-page-v7-native-installed-20261105/README.md)
qualifies a bounded direct typed SDK path on the issued rich Note/Task source.
Its [native fault follow-up](evidence/generated-ordinary-page-v7-installed-faults-20261105/README.md)
observes membership refusal, mapped Key collation and selected-column type
drift, transaction-setting drift, server byte guards on visible and lookahead
rows, and cancellation of an actually lock-blocked issued statement. All 15
direct native leases closed; restored fixture state and an observer-excluded
activity census are retained. The earlier non-Key payload collation refusal
expectation was a harness error; only the mapped Key has this Page profile's
physical C-collation precondition. Batten's [installed local same-Host HTTP
packet](../../../../batten/docs/helix/04-build/evidence/batten-api4-page7-installed-a8-http-run07-20261105/README.md)
and [API4 Relay Chromium packet](../../../../batten/docs/helix/04-build/evidence/batten-lintel-api4-page7-relay-browser-20261105/README.md)
qualify their separate recorded paths. The local HTTP server was then stopped
with its final 141-open/141-closed PID multiset; PostgreSQL remained running
for subsequent host work. The browser packet exercises Note Relay, not
ordinary SDK Page. The
[local Workerd `/7` packet](../../../../batten/docs/helix/04-build/evidence/workerd-lintel-api4-profile7-20261105/README.md)
observes the checked-in Worker entrypoint, an exact 32-wheel Pyodide runtime
closure and API4 GraphQL/Relay Note and Task operations against the same
profile `/7` artifact. Eight requests include six valid operations with 12
opened/closed native backend PIDs and two invalid-cursor refusals before
backend acquisition. The lazy environment-binding correction is in the product
entrypoint; the Pyodide package inventory was measured in staged Node, while
the request replay ran in Workerd. The Worker mounts GraphQL only, so this does
not qualify ordinary Page routes or deployed Hyperdrive behavior.

The [installed native head-evolution packet](evidence/generated-ordinary-page-v7-installed-head-evolution-20261105/README.md)
records a compiled and committed generation-2 successor adding one nonunique
payload index. The same installed generation-1 Page artifact succeeded before
that change and returned `SCHEMA_MISMATCH` afterward, with zero issued Page SQL
attempts and one closed native lease in each reader process. The migration was
applied through a separate compiler-backed administrative environment; this
does not qualify compiler-free migration deployment or Host-level stale-head
delivery. Maximum Page-capacity proof, Host-level fault delivery, deployed hosts
and broader ORM behavior remain open.

### Next generated ORM semantic family: one required to-one inner join

The following G1–G3 increment is one authored required to-one inner join
through the existing `Query.join(relationship, *, how=None)` shape, followed
by typed selection of root and target Fields, filter/`where`, order, limit and
`all`. No query registry or capture decorator becomes an application
requirement. The captured `umf_access.dsl.Query._join` already defaults a
`RequiredJoin` to `inner` and its `Joined` context types root/target selection;
its broader three-edge, optional/left and alias support is not qualification
for ordinary generated calls. The frozen pre-`/8` generated client refuses `join`
and its generated protocol advertises `NoReturn`. Reuse the existing concrete
`RequiredJoin`/`RequiredRelationship` carrier and `Query.join` signature from
verified source metadata; do not invent another public relationship class or
invoke capture-only query rendering at runtime. The per-artifact client checks
the exact admitted relationship identity, source owner, target Record/Key and
direction before producing an inert joined terminal. It preserves ordered
selected tuple types and rejects Field/predicate/order objects from another
owner or artifact.
The pre-`/8` `GeneratedReadColumn._predicate` captures only `(predicateId,
sourceField, values)` in its node; `_where_from_predicate` can resolve that
only because the existing call has one root. The successor generated
expression must retain the owning Record/side and per-client provenance from
the original verified `FieldRef` or an equivalent nominal binding before
building the joined Boolean tree. It must not infer the owner from a shared
source Field ID, predicate hash or caller text. Keep the old root-only node
bytes and profiles unchanged.

Weft Rust owns a new, additive, closed issuer profile after `/7` (working
`weft.generated-read-algebra/8`, ABI 1.8; identifiers remain provisional until
issuer/verifier agreement). It derives one eligible or explicitly refused
required Relationship from original UMF and physical binding: original
module/ID, directed source and target Records, target Key, `targetMultiplicity`
minimum **and** maximum of one, ordered source-to-target native pairs, and
to-one binding. Current `weft-core/raw_read.rs` validates the maximum and
to-one flag but does not validate the minimum. The issuer owns the fixed SQL
join/aliases, transition, Field/predicate/order fragments, exact parameter
slots, output owner/ordinal/native type/OID/codecs, deterministic order and
native byte guard. Caller input selects only issued IDs and typed values;
Python cannot synthesize a join predicate, SQL identifier or target Key. The
existing `/7` Page and Relay meanings are retained under the new whole-root
version/digest rules; `/5`–`/7` artifacts, descriptors and receipts remain
immutable. Finalize cycle-free whole-root digest normalization before freezing
the new schema and do not claim old descriptor bytes are reproduced.

UMF build registers the new Weft issuer in
`python/umf_access_build/src/umf_access/build/generated_native.py` and emits
typed relationship and joined-query protocol members from
`python/umf_access_build/src/umf_access/build/catalog.py`. The current
`umf.native-table-source/2` contains verified tables, columns and checks but
no Relationship or native pair inventory. Add a closed, versioned native
relationship projection (working `/3`) from the original verified deployment
and exact binding; its admission joins original source/target Field and Key
identities to physical table/column pairs. The verified deployment already
retains `expectedCatalog.keys` and `expectedCatalog.foreignKeys`, while `/2`
currently drops them. Project their exact original declaration and verified
catalog IDs/names/ordered columns into `/3`; native columns have names and
Field refs, not independent column IDs. The verified deployment/catalog
path must establish whatever physical FK/uniqueness fact is claimed. Until
then, native inner-join behavior means only visible matching target rows are
returned under row-level security; required source metadata alone does not
promise every root row survives target policy or corrupt native data.
Use an additive closed Weft issuer request for this profile: the existing
request has only version, target, binding and module, and its binding does not
contain verified deployment Key/FK catalog facts. UMF build first compiles and
verifies the deployment with its build-only codegen, then supplies the `/3`
native projection alongside the original binding to the new Rust issuer.
Weft checks source, configuration and bundle digests against the binding's
native lifecycle and original model, and checks exact Relationship/Key and
physical pair correspondence. A digest-consistent issuer request is a
build-declared input, not independent deployment trust; UMF's verified-bundle
provenance, final inventory, receipt and installed trust reference provide
that authority. Runtime consumes only the admitted inert artifact and never
loads the compiler to repair missing join metadata.

The existing `umf.generated-read-call/2`, `BoundReadProgramV3` and result
checks describe root-only Field IDs and outputs. A new closed joined call and
result/frame version must retain root, one issued Relationship ID, ordered
owner-qualified selection, issued Boolean predicates and orders, bounded
limit and `all` terminal, plus exact output owner/ordinal/codec pins. The
standard-library executor exposes public bind and pure result-validation
methods that rederive authoritative pins from the verified artifact; the
client materializes the typed selected tuple independently. Batten adds a
disjoint ordinary statement read route through those public APIs and reuses
Host authority, deadlines, native role/head checks, byte guards and finally
closed leases. Neutral Host core and existing Page/Relay routes do not parse
the join. Lintel prepared API `/4` names profile `/7` exactly; it cannot be
relabeled `/8`. A later versioned prepared API or a separately admitted `/7`
artifact is required before claiming joined-profile same-artifact Lintel
coexistence.

Decisive qualification uses an original two-Record required relationship and
physical binding with target Key correspondence, independent PostgreSQL 18
results under native row-level security, root and target Field selection
including same-named Fields, predicates on both owners, target ordering with
root-Key ties, bounded limit, exact scalar/OID output and closed leases.
Altered Relationship ID, direction, target Key, pair order, output owner/OID,
template hash, or another artifact's expression must refuse before native
acquisition. Check RLS-hidden target, absent/duplicate target where permitted,
role/head drift, cancellation and oversized frames without a compiler in the
installed runtime; mypy/Pyright must observe the typed joined tuple. Investigate
the source's requiredness-to-FK/unique enforcement and the exact result wire
and transport budgets before final schema/version freeze. Optional/left,
multi-hop, self/alias, joined Page, grouped, search, action, bulk and recovery
families remain unsupported by this increment.

The `/8` client, issuer and pure executor increment passed independent source
review on 2026-11-05. The public typed `.join` retains pre-join selection,
filters, orders and limits; mixed-owner and empty-tuple selections type-check.
Under [CONTRACT-907](../02-design/contracts/CONTRACT-907-generated-execution-package.md), the Runtime19/executor11/Build29 cohort, pinned to Weft `0.4.67.dev1` and
codegen ABI `a8`, passed Sol's packaging review. Installed Runtime19/executor11
fully admitted three genuine, unpatched compiler-issued artifacts, prepared
owner-qualified joined calls, and Build29 emitted/imported/type-checked each
SDK from its exact source, binding, configuration, verified deployment bundle
and target. See the
[package and pure admission packet](evidence/generated-required-inner-join-v8-package19-20261105/README.md)
for artifact, receipt, source, target, algebra and SDK hashes plus raw gate
records. This remains packaging and pure admission evidence: no generated statement was
executed, and no Host/driver call or database behavior was exercised. The Runtime18/
executor10/Build28 cohort remains preserved as packaging-only diagnostics; its
full artifact admission failed and Build28's same-name SDK path is superseded by
the Build29 correction. The first Runtime19 PostgreSQL read executed and closed
its lease, then refused the result because immutable output metadata had not
been copied into JSON containers. Runtime20 bounds and owns the response
before validating the frame against the issued call. [Runtime19 diagnostic](evidence/generated-required-inner-join-native19-frame-failure-20261105/README.md)

Installed Runtime20/executor11 and SDKs emitted by Build30 passed all three
required-inner join fixtures on macOS arm64, CPython 3.11.17 and PostgreSQL 18.6.
The SDK digests match the original Build28 artifacts. Across the three
fixtures, 24 statement reads opened and closed 24 leases, and 15 refusals
opened none. The reader distribution closure excludes Weft, UMF codegen,
UMF build tools and the JavaScript engine. [Runtime20 and Build30 native replay](evidence/generated-required-inner-join-v8-runtime20-pg18-20261110/README.md)

The separate [native fixture administration packet](evidence/generated-required-inner-join-v8-fixture-20261105/README.md)
retains the three original-source/deployment candidates and their approved
local PostgreSQL 18 setup. One uses the original Task primary-Key FK. A
second keeps Task's primary Key while joining through a distinct required
`noteRef` Field. A third gives both Records the same authored Field names.
Direct administrative SQL observes actor-visible a/e/f and other-visible d,
with root/target RLS ownership deliberately differing on b/c. This is an
independent native oracle, not generated `/8` execution. The legacy setup API
uses a compiler in the explicit build environment. Compiler-free migration,
managed hosts and wider ORM families remain open.

The native `/5` source candidate now has a constructor-time immutable route
registry, pure cursor preflight and held-request execution. Its
[source acceptance evidence](evidence/native-v5-cursor-20261104/README.md)
records PostgreSQL 18.6 paging flags, cursor context refusal, real membership
revocation/restoration, controlled cancellation and native/expanded frame
limits. A separate genuine Note/Task fixture proves distinct values for the
same Key and `getMany` on one held lease pair. The ordinary read in that run
is a count, not a full SDK/carrier qualification. Earlier constructors remain
compatible, and the corrected receipt uses measured lease/query counters.
This is source-level local fixture evidence. The exact runtime dev15/executor
a7/build dev25 [wheel cohort and installed replay](evidence/generated-execution-v5-final-wheels-20261104/README.md)
also pass: installed runtime/executor load without build, Weft or codegen
packages, preserve nine Note carriers across two connection projections and
execute the first eight through `getMany`. This is direct native API evidence,
not a generated SDK journey. Historical `/4` artifact admission also passes.
A later [Batten installed-wheel receipt](../../../../batten/docs/helix/04-build/evidence/local-batten-lintel-api3-http-installed-20261105/browser-README.md)
qualifies the bounded local macOS API3 HTTP/Chromium path with these frozen
runtime/executor wheels and Lintel a4. Note/Task connections and Node/getMany
share one held native pair; malformed cursors open no lease. Chromium verifies
first=0, opaque continuation, ordered store merge/exhaustion, four scalar wire
values and principal-store isolation. That is a frontend/native connection
journey, not an ordinary generated SDK `/5` or full ORM claim. A subsequent [real local Workerd receipt](../../../../batten/docs/helix/04-build/evidence/workerd-lintel-api3-20261105/README.md)
also qualifies the bounded API3 `/5` connection path with these frozen wheels:
paging, mixed-root Node operations, exact scalar wire values and two-lease
custody run against macOS PostgreSQL through local Hyperdrive TCP. Its synthetic
identity, native output-guard and deployed-platform limits are explicit. Linux
`/5`, ordinary generated SDK `/5` and deployed-platform evidence remain
separate; the qualified `/4` census below is unchanged.

### Current generated ORM coverage census

This census describes runtime dev14 / executor a6 with issued algebra `/4`,
not the existing compiler-backed DSL's full support. Its source basis is
`python/umf_access/src/umf_access/unified/generated_client.py` and the generated
execution contract. The names remain available while unsupported forms refuse;
method-name parity alone is not implementation parity.

| Family | Current generated behavior | Remaining preservation gate |
| --- | --- | --- |
| `filter`, `order_by`, `limit`, `select` | Composes issued Boolean predicates, ordering and selected columns within the closed root profile. | All supported legacy expressions, target meanings and legal combinations; no arbitrary SQL or compiler fallback. |
| `all`, `first`, `one`, `get` | Typed rows/tuples, exact issued Key identity, native byte/row/cardinality guards. | Broader roots/carriers and supported terminal combinations; non-`all` terminals currently refuse an authored limit. |
| `count`, `exists` | Issued filtered scalar terminals. | Selected columns, ordering and limits currently refuse; any previously supported combinations need explicit successor coverage. |
| Primary-Key batch | Native ordered true batch preserves duplicates/missing positions in the held request snapshot. | Lintel exposes only its separately qualified string-Key/scalar subset; this is not relationship batching. |
| `page`, `join`, `group_by`, `having` | Explicit `UNSUPPORTED` in the generated client. | Generated paging, join, aggregation/grouping and having semantics plus their native/type/absence corpus. The proposed Relay family alone does not close these. |
| `related`, `include_keys`, `search`, `into` | Explicit `UNSUPPORTED` in the generated client. | Relationship/navigation, bounded related keys, search and typed output projection with original semantic ownership. |
| Actions, writes, bulk and observe/recovery | No generated replacement qualified by the read/batch receipts. | Exact native effects, original invocation keys, receipts, cancellation and recovered/unknown outcomes without build dependencies. |

G1–G3 remain open until each required family and supported composition has its
own generated implementation and evidence. The census cannot turn a refusal into
feature completion or silently remove previously supported meaning.

Validation adds compiler-absence, tampered/stale/untrusted artifact, unknown operator,
capacity and incompatible-target controls to the existing minimal behavior corpus.
If an uploaded-UMF authoring profile is selected, its tests must prove bounded
compilation and verified readmission. Normal generated execution must refuse
source-only inputs without entering a compiler. The current owner request authorizes implementation and required local tests for
these generated ORM slices. Credentials, external applies, publication and live
production changes retain their concrete review boundaries.

### Generated read v3 facade correction (2026-11-04)

The v3 build-emitted `GeneratedReadQuery` Protocol now retains the G3 typed
terminal surface and exact generated Key type on `get`. The generated SDK
positive and negative strict typing probes, focused Chromium table-deployment
vectors, and dev20 direct-wheel/sdist parity are recorded in
[generated-read-v3-sdk-dev20 evidence](evidence/generated-read-v3-sdk-dev20.md).
The native PostgreSQL 18 receipt is separately linked there and used the prior
build-package candidate. This closes only the v3 facade typing gap; the broader
ORM and G3-to-G4 completion criteria remain open.

### Compiler-free migration administration candidate

Runtime21/Build31 add a digest-pinned complete migration-chain artifact and
build-time seed programs under CONTRACT-081. The installed Psycopg runtime on
macOS arm64 and Linux aarch64 with PostgreSQL 18.6 passed seeded initial apply, append, caller
rollback, native seed failure rollback, replay, fresh-transaction recovery,
native schema/ACL drift and shared-read lock contention. The fresh offline
eight-distribution admin closure excludes UMF codegen, Weft and the JavaScript
engine. The legacy compiler-backed inspection and historical replay passed
separately. [Installed migration evidence](evidence/prepared-migrations-runtime21-20261110/README.md)

The reader cohort remains Runtime20/executor11. The exact original /8
root-positive read artifact and Lintel API 5 passed installed Linux aarch64
with CPython 3.11.18 and PostgreSQL 18.6. The migration installer preserves
the read artifact and public Batten Host contract.
[Linux replay](../../../../batten/docs/helix/04-build/evidence/linux-join8-api5-runtime20-20261110/README.md)

### SQLite and D1 native target

The Cloudflare-native path selects the D1 projection of the original root-positive
UMF source. Build-time lowering emits the initial schema, head checks and
bounded owner-scoped statements. Deployment consumes the pinned artifact.
The SQLite oracle passed atomic initial migration rollback, repeat-install
refusal, exact Decimal(8,2) storage, immediate foreign keys, join target
visibility, and catalog drift refusal. A local Python Workerd replay used the
D1 binding to install, inspect and refuse repeat installation.
[Migration evidence](evidence/d1-initial-migration-20261110/README.md) · [Lifecycle contract](../02-design/contracts/CONTRACT-081-table-lifecycle.md#sqlite-and-cloudflare-d1-read-target)

The bounded emitter is in UMF build tooling. General SQLite/D1 Weft lowering
and PostgreSQL policy equivalence remain separate work.
D1 person writes and additive-table forward migration passed local native
qualification. Broader schema evolution remains open.
[Forward migration evidence](evidence/d1-forward-migration-20261110/README.md)

Prepared D1 forward migration now supports physical table and column
renames. The managed Worker replay qualified preservation of rows, foreign
keys and write receipts, atomic rollback on successor-guard failure, and
fresh-primary recovery after an uncertain reply.
[Managed rename evidence](evidence/d1-managed-physical-renames-20261111/README.md)

The managed D1 column rebuild qualified a required column addition with an
explicit backfill, an approved removal and exact Decimal/text conversions.
It proved rollback on conversion and row-copy failures and recovered the
successor head after a simulated lost reply.
[Managed column-change evidence](evidence/d1-managed-column-changes-20261111/README.md)
