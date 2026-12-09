# Generated-read v8 native-source3 test fixtures

`deployment-bundle.json`, `source.umf.json`, and `binding.json` are the retained positive Weft67 source fixture. Two additional bundles are independently compiled and verified with installed UMF codegen8 for Build28 tests that ensure bundle verification alone is insufficient:

- `source-variant-bundle.json` uses the same configuration but changes the original document ID, so the source digest differs while the configuration digest stays fixed. `source-variant.umf.json` is the exact bundled source.
- `configuration-variant-bundle.json` keeps the exact positive source bytes but uses the separately verified `batten8_demo` configuration from the task-local root fixture, so the configuration and deployment digests differ.

The tests verify all bundles through the compiler API in an installed build environment; isolated source tests use exact fixture outputs and exercise the builder's digest/lifecycle comparison after that verifier boundary. No database or native-runtime execution claim follows from these JSON fixtures.
