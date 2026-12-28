# Rust vendored-crate patches

Each file is the difference between a pinned crates.io release and the copy under `crates/umf-core/vendor/`:
`patch -p1` applied to the pinned release gives the vendored tree, less the upstream paths that
`scripts/check-vendor-patches.py` lists per crate as not vendored (such as `Cargo.lock` or hashbrown's `tests/`).
Cargo needs the patched sources on disk, so the tree stays checked in. `python scripts/check-vendor-patches.py`
downloads each pinned release, removes the listed paths, applies its patch and reports every file that still
differs from the tree.

These are the only approved edits to vendored code, apart from `json-syntax` 0.12.5, `json-ld-syntax` 0.21.4 and
`json-ld-core` 0.21.4, which still carry direct edits; the list is in `crates/umf-core/vendor/VENDOR-NOTES.md`.
UMF code cannot replace any of them: each changes behaviour inside a third-party parser or collection that UMF
only calls.

## hashbrown-0.12.3.patch, hashbrown-0.13.2.patch

- Reason: adds the `umf-deterministic-hash` feature so the default builder is
  `BuildHasherDefault<DefaultHasher>`. The JSON-LD crates build their maps with the default hasher, and UMF's
  portable JSON-LD graph must be deterministic across hosts, including wasm. Upstream's `ahash` default is
  per-target, and enabling its default features pulls `getrandom` 0.2, which does not build for
  `wasm32-unknown-unknown`.
- Upstream issue or PR: none found.
- Removal condition: json-ld and json-syntax release versions that no longer use hashbrown 0.12 or 0.13, or take a
  hasher parameter. json-ld 0.23 and json-syntax 0.13.1 exist; migrating to them has not been evaluated.

## json-ld-compaction-0.21.4.patch, json-ld-context-processing-0.21.4.patch, json-ld-expansion-0.21.4.patch

- Reason: JSON-LD 1.0 processing-mode rules, compact-IRI and index-container selection, framing nulls, and an event
  for dropped ID-only nodes. `VENDOR-NOTES.md` lists the behaviour each crate changes.
- Upstream issue or PR: none found.
- Removal condition: json-ld releases with equivalent behaviour. json-ld 0.23 exists; migrating to it has not been
  evaluated.

## oxttl-0.2.5.patch

- Reason: Turtle and TriG parsing with deterministic blank-node labels (`umf_blank_labels`), an ordered inventory of
  declared TriG graph blocks (`declared_graphs`), collection triples emitted in source order, and a standard-library
  hasher (`umf-deterministic-hash`). See `PROVENANCE.md` in the patched tree.
- Upstream issue or PR: none found. oxttl 0.2.6 has no source changes relative to 0.2.5.
- Removal condition: an oxttl release with equivalent deterministic labelling and graph inventory hooks, or a UMF
  Turtle/TriG parser.

## saphyr-parser-0.1.0.patch

- Reason: an immutable `ScanProfile` (`Yaml12`, `PythonRuamel12`) so the scanner treats NEL, LS and PS as breaks
  the way ruamel does, for Python-compatible YAML behaviour. The decision record named in `UPSTREAM.md`
  (`sol-yaml-parser-profile-decision.json`) is not in the repository. The patch also replaces the manifest with a
  production-only one, so upstream dev tools stay out of the offline build graph.
- Upstream issue or PR: none found. saphyr-parser 0.4.1 has no break-character profile.
- Removal condition: an upstream scanner option for ruamel-compatible breaks.
