# Build

Keep project implementation guidance here. Track execution work in the
chosen runtime's work tracker, with references to governing artifacts.


The [implementation plan](implementation-plan.md) indexes product-wide gates
and preserves the dated execution record. Use the relevant active plan for changes:
[metamodel authority](metamodel-authority-plan.md), [shared Rust and compiler-free
generated access](rust-migration-plan.md), or [repository assets](repository-size-plan.md).

The [workflow DSL plan](workflow-dsl-plan.md) reviews GitHub issues #163–#170
and sequences exact scalar duration, workflow interchange and compilation,
external effects, routing, guards, waits, enrollment and consumer conformance.

The [security field-protection plan](security-field-protection-plan.md) (draft,
2026-10-13; owner directed the build-out on 2026-10-14) sequences row/attribute
security, masking and tokenization as a shared extension for PostgreSQL 18 and
Unity Catalog, with Truss/Ashlar forward-compatibility constraints. Its upstream
amendments P-A..P-G were applied to FEAT-008, CONTRACT-062/063, SD-008,
STP-056/057 and the security case inventory on 2026-10-14; the gate is 145
required cases with 26 accepted and 13 new `not-run` field-protection cases.
That inventory records the planning checkpoint; see the implementation plan for subsequently qualified security subsets.

[Unified generated Python access](guides/unified-python-access.md) implements
the common model/query/action API on UMF 0.10. SQL compilation remains in Weft.
[Execution evidence](evidence/unified-python-access.md) distinguishes the tested
Python cut from the broader Praxis requirements.
