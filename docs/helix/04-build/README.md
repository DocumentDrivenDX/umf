# Build

[Guides](guides/) are the user and integration documentation (the [Actions guide](guides/actions/index.md) is rendered
by `scripts/actions-docs/build.ts`). The [Rust migration plan](rust-migration-plan.md) and the
[Supreme Court mirror plan](supreme-court-mirror-plan.md) are read by tooling and kept. Open work is in the
repository [ROADMAP](../../../ROADMAP.md). Do not commit run output, receipts or evidence here; CI uploads
run output as workflow artifacts.

## Local oracle scripts

Some scripts compare UMF with a local TableSpec checkout. CI does not run them. Their default paths are
placeholders such as `/home/user/...`, so set these values before you run them:

| Script | Set |
| --- | --- |
| `scripts/core-ideals/cardinality-tablespec-oracle.ts`, `cardinality-tablespec-profile-oracle.ts`, `facets-tablespec-oracle.ts`, `facets-tablespec-profile-oracle.ts` | `UMF_TABLESPEC_PYTHON` and `JAVA_HOME` |
| `scripts/core-ideals/key-tablespec-oracle.ts`, `key-tablespec-discovery-oracle.ts`, `relationship-tablespec-oracle.ts`, `relationship-tablespec-discovery-oracle.ts` | `UMF_TABLESPEC_PYTHON` |
| `scripts/domain-packs/build-datasets.ts` | `TABLESPEC_PYTHON` |
| `scripts/tablespec-sources.ts` | The path of the TableSpec checkout, as the first argument |

`UMF_TABLESPEC_PYTHON` and `TABLESPEC_PYTHON` are the Python executable of the TableSpec environment. `JAVA_HOME` is
a Java installation for Spark; the recorded runs used OpenJDK 21.
