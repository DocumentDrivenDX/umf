# Snapshot notes

`sources/pyproject.toml` differs from the upstream file in one line. The `authors` entry held a person's name and
email address. It now holds a placeholder, because this repository does not keep personal details in committed files.

| `pyproject.toml` | SHA-256 |
| --- | --- |
| Upstream, at the commit in `sources.json` | `04679004a5690502b9f01e8180e16263aa0f95a3f8bff212aeab0d8c3ea5f910` |
| This copy, as recorded in `sources.json` | `50ccb455f5b84b123c5aa798bc2650c5c3ffb826b5eef8d867c4947db1a694b3` |

The digest in `sources.json` therefore identifies this copy, not the upstream file. The other files in `sources/` are
unchanged upstream content.

`scripts/tablespec-sources.ts` copies the upstream file again. After running it, replace the `authors` entry and
update the digest before you commit.

This note is a separate file because recorded evidence contains the digests of `README.md` and `sources.json`.
