# Working in UMF

UMF is a metamodel and schema interchange fabric. The Rust workspace (`crates/`) owns document validation,
registry semantics and adapters; `bindings/` expose it to Python (PyO3), Node/Bun (native addon) and browsers (WASM);
`src/` is the TypeScript host layer; `python/` holds `umf-core`, `umf_codegen` and `umf_access`; `spec/` and
`fixtures/` are the specification data; `docs/helix/` has the requirements, design (ADRs, contracts) and guides.

- Never silently lose meaning: preserve native semantics and unknown content, and make cross-system loss explicit.
- Tests: `cargo test --locked`; `python -m pytest python/tests`; Bun tests need the native addon, so build it first
  (`cargo build -p umf-core-node --features native-postgresql`, copy the library to
  `bindings/core/node/umf_core_node.node`) and run `bun scripts/run-tests.ts --exclude-file scripts/slow-tests.txt`.
- CI is `.github/workflows/ci.yml` (Linux only; slow suites run nightly). Keep it green; do not skip tests to make
  it green without a one-line reason in `scripts/known-failures.txt`.
- A draft pull request gets quick checks only; mark it ready for review to get the full run. A new push cancels the
  older run of the same pull request.
- Do not commit run output, receipts, evidence, screenshots-as-proof or built artifacts; CI keeps run output as
  workflow artifacts. A size guard fails the build for large tracked files.
- Versions: `python scripts/set-version.py X.Y.Z` edits every manifest and regenerates derived files; then
  `python scripts/check-release-versions.py --access`.
- Generated files: `python3 scripts/regenerate.py` (Python 3.11+) regenerates all of them in dependency order, so one
  command and one commit fix a stale file; `--check` lists every stale generator, as CI does.
- Releases: push tag `umf-vX.Y.Z` from main to qualify the artifacts. Dispatch the PyPI publishers on main, then finalize with `.github/workflows/release.yml` using the tagged run ID. Never publish from a laptop.
- Docs: edit sources under `docs/helix/` and `site/`; `pages.yml` builds the site. Keep claims to what CI tests.

## Comment and suppression contract
Comments only for URL-backed external quirks, Rust `// SAFETY:`, `@covers`/`ADR-`/`CONTRACT-`/`TD-` references where non-obvious,
public API docs for externally consumed libraries, license headers and build directives.
Every suppression carries a reason; Rust `#[allow]`/`#[expect]` use `reason = "..."` and never blanket allows.
No history, bead IDs, review findings, dividers, commented-out code or unlinked TODOs.
