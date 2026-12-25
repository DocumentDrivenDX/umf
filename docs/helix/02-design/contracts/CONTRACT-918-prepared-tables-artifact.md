---
ddx:
  id: CONTRACT-918
  type: contract
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: SD-040
      kind: informed_by
    - id: ADR-010
      kind: informed_by
    - id: CONTRACT-081
      kind: references
  schemas:
    - id: umf.prepared-tables
      version: "1"
      title: Prepared tables artifact, one per database
      path: docs/helix/02-design/contracts/schemas/prepared-tables-1.schema.json
      schemaFormat: json-schema
---

# CONTRACT-918: The prepared tables artifact

**Profile:** `umf.prepared-tables/1`. **Status:** draft. Specified by
[SD-040](../solution-designs/SD-040-tables-served-from-prepared-results.md); this
contract covers the artifact and `preparedTables/admit`. `preparedTables/bind` and the
issuer are separate slices.

## The artifact

An operator writes one artifact per database. A host admits it and serves declared
tables from it with no authoring package. The members are in the schema; the rules
the schema cannot state follow.

- **Digests.** Every digest is lowercase SHA-256 hex over RFC 8785 canonical JSON of
  the object without its own digest member. `sourceDigest` is the SHA-256 of the
  UTF-8 bytes of `source.utf8`. A number in the artifact is an integer within the
  safe range; any other number is refused.
- **`artifactDigest`** covers every member except itself and `signature`.
- **`issuer`** is for diagnosis and is never compared.
- **Signature.** The artifact carries none. A later optional `signature` member, at
  the top level beside `artifactDigest` and outside its digest, can be added without
  a version change: the schema reserves the name and `admit` refuses the member
  until a verifier is specified.

## `preparedTables/admit`

A pure function in the one dispatch.

- **Request:** `{"artifact": <UTF-8 JSON text>, "trustedDigest": <hex>, "expect": {"target", "operationProfile"}, "references": {<module>: <installation reference>}}`.
  It takes text so the digest covers the bytes the host read.
- **Result:** `{"artifactDigest", "modules": {<module>: {"bundle", "binding", "lifecycle", "configuration", "bundleDigest", "sourceDigest", "configurationDigest", "operations": {<id>: {"kind", "entryDigest", "shapes"}}, "readSets": {<id>: {"entryDigest"}}}}}`.
- **Checks, in order:** size and strict JSON; artifact version; members; the pin and
  recomputed `artifactDigest`; the operation profile; for each module its deployment
  version, the bundle, source and configuration digests, the binding against the
  bundle, and each entry and program (version, then digest); the target and operation
  profile against `expect`; each reference against its module.

## Refusals

Raised before any statement runs, as the error code with a JSON pointer path.

| Code | When |
| --- | --- |
| `PREPARED_TABLES_VERSION` | Unknown artifact version, operation profile, deployment version or program version |
| `PREPARED_TABLES_SHAPE` | Not strict JSON, a duplicate, missing or unknown member, the reserved `signature`, a non-integer number, or more than 32 MiB |
| `PREPARED_TABLES_DIGEST` | The pin or a recomputed digest differs, or the binding disagrees with the bundle |
| `PREPARED_TABLES_PROFILE` | The target or operation profile differs from `expect` |
| `PREPARED_TABLES_STALE` | A module's digests differ from its reference, or a referenced module is absent |

`PREPARED_TABLES_MISSING`, `PREPARED_OPERATION_*` and `bind` belong to the host and to
later slices.

## Proof

`fixtures/prepared-tables/admit.cases.json`: one valid artifact and every refusal above.
