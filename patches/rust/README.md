# Rust vendored-crate patches

Each file is the complete difference between a pinned crates.io release and the copy under
`crates/umf-core/vendor/`: `patch -p1` applied to the pinned release gives the vendored tree. Cargo needs the
patched sources on disk, so the tree stays checked in. `python scripts/check-vendor-patches.py` downloads each
pinned release, applies its patch and compares the result with the tree. The vendored trees omit upstream
`.cargo_vcs_info.json`, `.gitignore`, `benches/`, `clippy.toml`, `tests/` and `Cargo.lock` where absent.

These are the only approved edits to vendored code; the list is in `crates/umf-core/vendor/VENDOR-NOTES.md`.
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
