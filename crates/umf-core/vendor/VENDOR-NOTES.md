# Vendored and patched dependencies

## Approved exceptions

Vendored code is read-only except for reverting to the pinned upstream and the patch files in
`patches/rust/`, described in `patches/rust/README.md`. The trees below equal the pinned crates.io release plus
that patch, less the upstream paths listed in `scripts/check-vendor-patches.py`, which checks them:

- `hashbrown` 0.12.3: `patches/rust/hashbrown-0.12.3.patch`
- `hashbrown` 0.13.2: `patches/rust/hashbrown-0.13.2.patch`
- `json-ld-compaction` 0.21.4: `patches/rust/json-ld-compaction-0.21.4.patch`
- `json-ld-context-processing` 0.21.4: `patches/rust/json-ld-context-processing-0.21.4.patch`
- `json-ld-expansion` 0.21.4: `patches/rust/json-ld-expansion-0.21.4.patch`
- `oxttl` 0.2.5: `patches/rust/oxttl-0.2.5.patch`
- `saphyr-parser` 0.1.0: `patches/rust/saphyr-parser-0.1.0.patch`

`json-syntax` 0.12.5, `json-ld-syntax` 0.21.4 and `json-ld-core` 0.21.4 still carry direct edits and have no
approved patch file yet.

umf-core builds these crates from the source in this directory, not from
crates.io. Original manifests and license files are retained.

- `hashbrown` 0.12.3 and 0.13.2 add an opt-in `umf-deterministic-hash`
  profile. In that profile the default builder is
  `BuildHasherDefault<std::collections::hash_map::DefaultHasher>` and the
  default collection constructors remain available. Their ordinary upstream
  `ahash` profile is unchanged.
- `json-syntax` 0.12.5 disables hashbrown defaults and selects the
  deterministic profile.
- `json-ld-syntax` 0.21.4 selects the deterministic hashbrown profile and adds
  the `list of lists` and `recursive context inclusion` error codes.
- `json-ld-core` 0.21.4 selects the deterministic hashbrown profile and
  changes JSON-LD behaviour:
  - a node keeps an explicit `"@id": null` (`Node::null_id`) from expansion
    back to JSON;
  - a node's included nodes serialize under `@included`, not `@include`;
  - RDF conversion with compound-literal direction emits the `rdf:value`,
    `rdf:direction` and `rdf:language` triples, with lower-case language tags;
  - a number with no fractional part and magnitude below 1e21 converts to
    `xsd:integer`; any other number converts to `xsd:double` in
    `canonical_double` form, which umf-core also calls directly;
  - i18n datatype IRIs use lower-case language tags, and `#_ltr` / `#_rtl`
    when there is no language.
  - flattening remaps blank-node property identifiers through the same issuer
    used for subjects, types and references, retains type-only members of
    named graphs, and tracks omitted ID-only declarations from `@included`.
    Unordered property values use exact signed decimal and JSON literal
    equality while retaining the first lexical representation.
- `json-ld-context-processing` 0.21.4 applies JSON-LD 1.0 rules in 1.0
  processing mode where upstream applies 1.1 rules (prefix flags,
  `@direction`, `@vocab` values, recursive remote contexts), keeps
  colon-qualified identifiers that are not valid IRIs, and accepts `@index`
  on a reverse property only with an index container.
- `json-ld-expansion` 0.21.4 expands keys ahead of an object's local context
  only when a previous context exists, records an `@id` that expands to null,
  reports lists of lists in JSON-LD 1.0 mode when a list really holds a list,
  and emits an event for the omission of a free-floating ID-only node.
- `json-ld-compaction` 0.21.4 picks the shortest compact IRI (then the
  lexically least), expands a custom index's compact prefix before choosing
  the container key, honours `compactArrays: false` in index containers,
  and keeps the outer graph array when compacting flattened documents.
  Framing's synthetic nulls use primitive term selection in the effective
  context and use `@none` for container maps on fallback keys.
- `oxttl` 0.2.5: see `oxttl/PROVENANCE.md`. In UMF's blank-label mode the
  Turtle and TriG parser also emits each collection's `rdf:first` and
  `rdf:rest` triples, and a list item's property-list triples, in source order.
- `saphyr-parser` 0.1.0: see `saphyr-parser/UPSTREAM.md`.

## Published fork crates

A published umf-core cannot depend on this directory. Each patched crate, and
each crate that depends on one, is published as a fork crate named `umf-*`
(for example `umf-json-ld-core`) that carries exactly the source UMF builds.
`FORKS` in `scripts/registry/workspace-crates.py` lists them with their fork
versions. A fork version starts at the upstream version and moves to the next
patch version whenever its source or dependencies change.

When you change a file here, bump that crate's fork version in `FORKS`, and
the fork versions of every fork that depends on it. The release refuses a fork
version that is already on crates.io with different source or dependencies,
and the `registry-crates` CI job runs the same check on every pull request.
