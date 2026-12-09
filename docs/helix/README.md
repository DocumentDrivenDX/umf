# UMF project documentation

UMF is a machine-readable metamodel and schema interchange layer. It gives tools
a shared way to inspect, validate, edit and generate from schemas while preserving
native meaning. Versioned extensions hold system-specific semantics. Tools preserve
content they do not understand and report limits when they interpret or translate it.

The current model is **UMF 0.10.0**. The [authored metamodel](../../spec/metamodel/umf.yaml)
drives the core schema, types, validation rules and generated reference. The
checkout includes TypeScript and Python implementations. Native adapters and
directed projections each have their own version, supported subset and evidence.
The original JSON Schema and Protocol Buffers spike is part of the evidence
history; it does not define today's scope.

| Area | Start here |
| --- | --- |
| Product | [Vision](00-discover/product-vision.md), [functional requirements](01-frame/prd.md), [cross-cutting requirements](01-frame/cross-cutting-requirements.md) |
| Model and interchange | [Architecture](02-design/architecture.md), [metamodel authority](02-design/contracts/CONTRACT-080-authoritative-metamodel.md), [adapter/reference profiles](05-deploy/reference/profiles.json) |
| Generated access | [Python guide](04-build/guides/unified-python-access.md), [common API contract](02-design/contracts/CONTRACT-079-unified-python-access.md), [generated execution contract](02-design/contracts/CONTRACT-907-generated-execution-package.md) |
| Action declarations | [Action guide](04-build/guides/actions/index.md) and [scoped qualification](04-build/evidence/actions-certification.md) |
| Sample models and data | [Domain packs](../../spec/domain-packs/), [roadmap](01-frame/domain-pack-roadmap.md), [on-demand assets](04-build/guides/on-demand-assets.md) |
| Verification and delivery | [Test plan](03-test/test-plan.md), [build and evidence index](04-build/README.md), [release notes](05-deploy/README.md) |

Use the [SDK 0.5.2 release notes](05-deploy/sdk-release-notes-0.5.2.md) for
the published PostgreSQL 18.6 cohort: declared native tables, typed queries,
bounded batches, seeds and forward migrations. Its host and compiler are separate
from the generated standard-library Python client. Newer compiler-free execution
has narrower, separate evidence, including [one required inner join per read on
PostgreSQL 18.6](04-build/evidence/generated-required-inner-join-v8-runtime20-pg18-20261110/README.md).
That packet does not qualify managed deployments, host routing or compiler-free
migration.

[ADR-006](02-design/adr/ADR-006-shared-rust-implementation.md) and the
[Rust migration plan](04-build/rust-migration-plan.md) define the shared-engine
target. Python codegen in this checkout still uses MiniRacer; neither full Rust
ownership nor JavaScript-engine-free Python tooling is established. The
[repository size plan](04-build/repository-size-plan.md) owns the 500 MB source
budget and historical asset restoration.
