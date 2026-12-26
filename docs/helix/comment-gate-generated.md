# Comment gate generated files

`.comment-gate-generated` lists committed files that the comment gate skips. Each line is one exact path; directories and patterns are not allowed.

For each of the 12 listed files: runtime asset, not reproducible from HEAD; originally built by `bun scripts/build-domain-pack-loaders.ts` with Bun 1.3.14 at commit 726a50ad4, sha256 pinned in release.json.

The files are two bundles that start with `// @bun`, copied into six directories:

| Bundle | Size | sha256 prefix |
| --- | --- | --- |
| `run.ts` | 591 KB | `78d174ca` |
| `read-publication.ts` | 250 KB | `2da3e350` |

Directories: `spec/loader-companion/1.0.0`, `spec/domain-packs/court-documents-loader-demo`, `spec/domain-packs/legal-appellate`, `spec/domain-packs/legal-supreme-court`, `spec/domain-packs/public-company-intelligence`, `spec/domain-packs/sec-filings-loader-demo`.

`release.json` and `scripts/assets/domain-packs.lock.json` pin the digests. Do not trim the bundles.
