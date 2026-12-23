---
ddx:
  id: DB-001
  type: decision-brief
  authoring:
    home: repo
  links:
    - {id: ADR-004, kind: informed_by, rev: git:e0e6da5ab930c919c39324ceba9382002c5bbb78}
    - {id: ADR-006, kind: informed_by, rev: git:e0e6da5ab930c919c39324ceba9382002c5bbb78}
    - {id: CONTRACT-069, kind: informed_by, rev: git:e0e6da5ab930c919c39324ceba9382002c5bbb78}
    - {id: CONTRACT-072, kind: informed_by, rev: git:e0e6da5ab930c919c39324ceba9382002c5bbb78}
    - {id: CONTRACT-081, kind: informed_by, rev: git:e0e6da5ab930c919c39324ceba9382002c5bbb78}
    - {id: FEAT-030, kind: informed_by, rev: git:e0e6da5ab930c919c39324ceba9382002c5bbb78}
---

# DB-001: Should raw-table execution and the table lifecycle leave the `umf_access` distribution?

## Context

`umf_access` is the hand-written Python runtime behind ADR-004's generated data
access API. At `e0e6da5ab` it is 65,399 lines in one distribution. About 35,230
of those lines execute against storage rather than describe access: the
raw-table adapters (5,626 lines across `postgres_*`, `unity_search`,
`delta_read`, `native_actions`, `managed_*`, `bulk`) and the `lifecycle`
package (29,604 lines: PostgreSQL ingress, ledgers, owner authority, row
originals, migration, and the `umf-table` CLI). The rest is the query DSL,
generated-client binding (`unified`), catalog build, protocols, codecs and
inert shared types (`engine_catalog`, `native_program`, `pages`, `types`).

The Truss and Ashlar adapters for the same protocols live in their engines'
repositories (CONTRACT-069). The raw-table adapters and the table lifecycle
live inside the access SDK. That asymmetry is the subject of this brief.

| Bound | Source | Effect on the choice |
|-------|--------|----------------------|
| One generated model/query/action API for every backend; backend drivers and compiler/runtime packages belong to consumer bindings | ADR-004 §Decision, §Concern Impact | Favors keeping execution out of the shared SDK package |
| UMF-owned shared semantics move to Rust, including adapters and portable deployment/migration planning; consumer connections, authorization, transactions and execution stay consumer-owned | ADR-006 §Decision | Splits lifecycle into planning (UMF) and execution (consumer or engine) |
| `umf_access` is one distribution in the UMF repository that ships the raw-table adapters, with `postgresql`, `databricks` and `spark` extras | CONTRACT-072 §Scope and Boundaries | Current text places the adapters in UMF; any option other than the status quo amends it |
| Engine adapters live in each engine's repository and pass `umf_access.conformance` there | CONTRACT-069 §Scope and Boundaries | Sets the pattern a separated table engine would follow |
| UMF owns deployment generation; "the UMF host runtime owns reviewed native program execution and migration"; the direct-table lifecycle stays separate from Truss/Ashlar authority | CONTRACT-081 §Scope and Boundaries | Current text places table execution and migration in UMF |
| All five governing artifacts above are `status: draft` | frontmatter at `e0e6da5ab` | None is an approved decision; the conflict between them is open |

Out of scope: moving the Truss or Ashlar adapters, Rust migration order under
ADR-006, and changes to generated client code. The distribution name is a
separate decision, recorded under Recommendation.

## Decision

Where does raw-table execution and the direct-table lifecycle ship: inside
`umf_access` as today, in a separate distribution in the UMF repository, or in
a separate table-engine repository beside Truss and Ashlar? The UMF owner
decides; the chosen option amends CONTRACT-072 and, for the third option,
CONTRACT-081.

## Options

- **A. Status quo.** One `umf_access` distribution holds the client runtime,
  catalog build, raw-table adapters and table lifecycle. Evidence:
  `python/umf_access/` at `e0e6da5ab`.
- **B. Split inside the UMF repository.** `umf_access` keeps the DSL,
  `unified` client binding, protocols, codecs, catalog build, inert shared
  types and `umf_access.conformance`. A new distribution in the same repository
  takes the raw-table adapters, `lifecycle` and the `umf-table` CLI, implements
  CONTRACT-072 protocols, and runs the conformance suite like an engine.
  Evidence: CONTRACT-069 adapter pattern; module inventory above.
- **C. Separate table-engine repository.** As B, but the new distribution
  lives in its own repository, released and qualified independently, as Truss
  and Ashlar are. Evidence: CONTRACT-069; CONTRACT-081 assigns execution to UMF
  today, so this option reverses that assignment.

## Evaluation

| Criterion | A. Status quo | B. Split in repo | C. Own repository |
|-----------|---------------|------------------|-------------------|
| Fit with ADR-004/ADR-006 ownership | Conflicts: drivers and execution ship in the shared SDK (ADR-004 §Concern Impact) | Package boundary matches; execution still governed in UMF under CONTRACT-081 | Matches; UMF keeps semantics and planning only |
| Dependency closure for a client-only consumer | Installs 35k lines of execution code; `psycopg` is imported lazily and declared nowhere in `pyproject.toml` | Client installs without lifecycle or adapters; engine declares its own drivers | Same as B |
| Symmetry with Truss/Ashlar (CONTRACT-069) | Asymmetric: tables are inside the SDK, graphs outside | Symmetric at the package level, not the repository level | Fully symmetric |
| Consumer migration cost | None | Import moves for `lifecycle` users (Batten, Lintel, Weft) and for Truss's `postgres_read.TimedOut`; Ashlar and Arras use only core modules | Same imports as B, plus cross-repository pins in CI |
| Release coupling with `umf-core` and the Rust core (ADR-006) | Single `0.10.x` line; no new coupling | Can stay on the unified `0.10.x` line | New version line to pin against `umf-core` and the Rust bindings; cost Unknown until ADR-006 settles which lifecycle parts are portable planning |
| Governing text to amend | None | CONTRACT-072 §Scope | CONTRACT-072 §Scope and CONTRACT-081 §Scope |

B and C fix the same problems for consumers: dependency closure, the ADR-004
conflict, and the misleading package boundary. They differ only on repository
and release ownership. C also reverses CONTRACT-081's assignment of table
execution to UMF, which B leaves to a later decision.

## Recommendation

**Recommendation**: B, a separate table-engine distribution inside the UMF
repository, on these conditions: the engine passes `umf_access.conformance` as
an engine adapter would, `umf_access` keeps re-export shims for one minor line
so Batten, Lintel, Weft and Truss can move imports, and the engine's
`pyproject.toml` declares `psycopg` and its other drivers explicitly.

B gets the consumer benefits of C without opening a second release line while
ADR-006 is still moving shared logic into the Rust core in this repository. The
package boundary it draws is the one C would need, so moving to C later is a
packaging change, not a redesign.

What would change it: if the owner decides UMF should not own table execution
and migration, amending CONTRACT-081, choose C. If the table engine gains a
separate owner or release cadence, also choose C.

### Separate decision: names

`umf_access` fits the half that stays: ADR-004 calls it a data access API. The
engine half should not carry "access". In the repository, `umf-tables` (import
`umf_tables`) matches the existing `umf.tables` extension (CONTRACT-081) and
the `umf-table` CLI. A separate repository under option C would take a family
name the owner chooses.

## Risks and Unknowns

| Risk or unknown | Bears on | Route |
|-----------------|----------|-------|
| Two `TimedOut` types exist (`protocols.py:180`, `postgres_read.py:43`); Truss imports the adapter one | Consumer migration | Merge into one core type before the split; owner decision on which shape |
| Boundary of the catalog build: `build/pg_privileges.py`, `build/postgres_writes.py`, `build/unity_search.py` are target-specific build code | Package boundary | Technical design for the split assigns each module |
| Which parts of `lifecycle` are portable planning that ADR-006 moves to Rust in UMF | Release coupling; B versus C | Owner decision with the ADR-006 migration plan |
| Consumer import sites were read from local checkouts on feature branches, not their default branches | Consumer migration | Recheck each consumer's default branch before the technical design |
| CONTRACT-072 names `postgresql`, `databricks` and `spark` extras that `pyproject.toml` does not declare | Dependency closure | Correct in the same change as the split, or separately under the status quo |

## Evidence

| Reference | Kind | Revision | Used for |
|-----------|------|----------|----------|
| `python/umf_access/src/umf_access/` line counts and imports | source | UMF `e0e6da5ab` | Module inventory, dependency closure |
| `python/umf_access/pyproject.toml` | source | UMF `e0e6da5ab` | Declared dependencies and extras |
| ADR-004, ADR-006, CONTRACT-069, CONTRACT-072, CONTRACT-081 | governing artifacts | UMF `e0e6da5ab` | Bounds |
| Batten `packages/batten-umf-postgres` imports of `umf_access.lifecycle` and `umf_access.unified` | consumer source | Batten `4eb7bd0` (`codex/approval-desk`) | Migration cost |
| Truss `packages/python/src/truss/access.py`, `scripts/check-module-boundaries.py` | consumer source | Truss `3b6bb312` (`thin-hosts-over-weft`) | Migration cost |
| Ashlar, Arras, Lintel, Weft `umf_access` import sites | consumer source | Ashlar `b6e23ffa`, Arras `22fd2e6`, Lintel `40ea3f6`, Weft `ca86d095` | Migration cost |

## Outcome — 2026-12-23

The owner decided that UMF owns no execution or migration application
([ADR-010](adr/ADR-010-pure-functions-one-interface-per-language.md)). That rules
out A and B. Raw-table execution and lifecycle execution leave UMF for the host;
deployment generation and migration planning stay in UMF as pure functions.
CONTRACT-081 §Scope and Boundaries is amended accordingly. Whether the code moves
into one host or into a host-side table-engine repository (option C), and when,
is ADR-010 open question 1.
