# Design

Start with [Architecture](architecture.md) for model authority, portable
processing, and build/runtime ownership. Contracts define exact behavior;
feature and story designs allocate their use. Decisions and evidence are separate.

- [ADR-005](adr/ADR-005-authoritative-metamodel.md) and
  [CONTRACT-080](contracts/CONTRACT-080-authoritative-metamodel.md) govern the
  authored core and its generated outputs.
- [ADR-004](adr/ADR-004-typed-data-access-sdk.md) and
  [CONTRACT-079](contracts/CONTRACT-079-unified-python-access.md) govern the
  generated table and ontology API; [CONTRACT-907](contracts/CONTRACT-907-generated-execution-package.md)
  governs the compiler-free deployment profile.
- [ADR-002](adr/ADR-002-bun-development-runtime.md) governs JavaScript development
  and browser verification. [ADR-006](adr/ADR-006-shared-rust-implementation.md)
  governs the shared-engine target.
- [CONTRACT-040](contracts/CONTRACT-040-core-ideals.md) keeps ideal admission,
  qualified delivery and native equivalence distinct.
