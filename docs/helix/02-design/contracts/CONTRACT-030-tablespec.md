---
ddx:
  id: CONTRACT-030
  type: contract
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: CONTRACT-001
      kind: informed_by
    - id: US-030
      kind: informed_by
---

# CONTRACT-030: TableSpec table schema ingestion

## Scope and Boundaries

`umf.tablespec` 0.1.0 is the legacy TableSpec version 1.0 import and interchange adapter.
Its complete encoding schema and package are under spec/extensions/tablespec. The pinned
model-generated schema is retained separately as native-model.schema.json; runtime Pydantic
validation and coercion are not reproduced by payload validation.

Every normative rule below carries a `Fixtures:` line (ADR-011 rule 3). Each case id in
those files starts with the numbers of the rules it covers. The cases call the operations
through the shared request dispatch as `tablespec/<operation>`; the request members are the
operation's own (`source`, `id`, `format`, `document`, `index`, `changes`, `files`), and
native values in `changes` use the NativeJson encoding.

The adapter does not execute Pydantic rules, translate data values, run native pipelines or
interpret arbitrary name references and sidecar migrations. Column-index IDs are local to
the captured ordering, not durable identity across schema evolution. Original source remains
in the payload; callers keep the UMF document to preserve unrelated core and extension
metadata when they export native content. Explicit schema projections are governed by
CONTRACT-033, CONTRACT-038 and CONTRACT-039.

## Monolithic tables

1. Import produces a document-scoped payload with profile `tablespec-table-1`, the exact
   NativeJson `root`, `originalSource` and `originalFormat` (`json` or `yaml`).

   Fixtures: fixtures/tablespec/import.cases.json

2. `importTableSpec(source,{id,format})` consumes a monolithic version 1.0 table with a
   `table_name` and a `columns` array. Any other root, version or shape fails with a
   `TABLESPEC_*` code; YAML that does not parse fails with `NATIVE_YAML_SYNTAX`.

   Fixtures: fixtures/tablespec/import.cases.json

3. Each column requires `name` and `data_type` strings, and column names are unique.

   Fixtures: fixtures/tablespec/import.cases.json

4. The table module records the native table name as its namespace and exposes one element
   per column with ID `column:<index>`, the column name, the optional description and the
   core scalar family defined in CONTRACT-001. `EMBEDDING` and unclassified types get no
   scalar family, and native nullability is not flattened.

   Fixtures: fixtures/tablespec/import.cases.json

5. Source metadata and unknown values remain exact. `exportTableSpec` returns the exact
   original source when the native tree is unchanged.

   Fixtures: fixtures/tablespec/import.cases.json, fixtures/tablespec/export.cases.json

6. `getTableSpecColumn(document,index)` returns a copy of the complete native column tree;
   an index outside the columns fails.

   Fixtures: fixtures/tablespec/access.cases.json

7. `getTableSpecTable(document)` returns a copy of the complete native table view using the
   NativeJson encoding for exact numeric tokens and unknown metadata. For split input the
   view holds the merged ordered columns and sibling derivations; it is not a flattened
   export. Shadowed inline columns and opaque sidecars remain in the source archive and are
   recovered with `exportTableSpecBundle`. Neither accessor normalizes native values or
   certifies native semantic validity. The Avro projection uses this accessor
   (`getTableSpecTable`) for its table-level loss reports.

   Fixtures: fixtures/tablespec/access.cases.json

8. `inspectTableSpec` validates core and the registered payload. `complete` stays false with
   `SEMANTICS_UNCHECKED`, because native semantic validators, coercion, conditions and
   pipelines are not executed.

   Fixtures: fixtures/tablespec/access.cases.json

9. A changed native tree exports as JSON, which is also valid YAML.

   Fixtures: fixtures/tablespec/export.cases.json

10. Unknown payload or NativeJson encoding fields block native export while remaining
    serializable in UMF. Unknown native fields do not block source recovery.

    Fixtures: fixtures/tablespec/export.cases.json

11. Derived core metadata (namespace, element names and scalar families) must agree with
    the native columns or export fails with `TABLESPEC_METADATA`; an unsynchronized core
    edit cannot silently disappear.

    Fixtures: fixtures/tablespec/export.cases.json

## Edits

12. `editTableSpecColumn(document,index,changes)` merges the supplied native fields on a
    copy, retains unspecified native fields and unrelated core and extension content, and
    recomputes name, description and scalar family. It does not certify native semantic
    validity; precision, scale and other rules still require native checks.

    Fixtures: fixtures/tablespec/edit.cases.json

13. A column edit rejects pre-existing metadata disagreement, duplicate names, malformed
    columns, an index outside the columns and unknown source encoding.

    Fixtures: fixtures/tablespec/edit.cases.json

14. Changing a column to an unclassified native type removes its previous scalar family.

    Fixtures: fixtures/tablespec/edit.cases.json

15. Both edit operations require `changes` to be a JSON mapping and reject any other value
    before merging.

    Fixtures: fixtures/tablespec/edit.cases.json

16. In the TypeScript host, both edit functions also reject custom prototypes, symbol or
    hidden fields and accessors before merging; getters are never invoked. The shared
    request dispatch receives JSON only, so the corpus cannot express these inputs. This is
    a host-only rule, checked by `tests/tablespec/boundaries.test.ts` and not by the corpus.

    Fixtures: untested

17. Ordinary native keys such as `__proto__` and `constructor` remain data and are copied.

    Fixtures: fixtures/tablespec/edit.cases.json

18. `editTableSpecTable(document,changes)` merges explicit table metadata on a copy and
    updates the module namespace when `table_name` changes. It retains existing column
    elements, attached metadata and the original source archive. It does not discover or
    rewrite references: callers may use it after column edits to repair `primary_key` or
    `context_column`, and each intermediate document remains an incompletely validated
    candidate.

    Fixtures: fixtures/tablespec/edit.cases.json

19. A table edit cannot replace `columns`, because column order and identity need separate
    operations. Version, native shape, stale-core and unknown-encoding guards still apply.

    Fixtures: fixtures/tablespec/edit.cases.json

## Split bundles

20. `importTableSpecBundle(files,{id})` accepts an explicit map of between 2 and 1000
    normalized relative paths to text, including `table.yaml` and at least one
    `columns/*.yaml`. Absolute, parent, dot or backslash paths fail with `TABLESPEC_PATH`.
    File enumeration is the caller's responsibility; the library performs no filesystem
    access.

    Fixtures: fixtures/tablespec/bundle.cases.json

21. The bundle keeps every supplied file under the optional payload member `splitFiles`.
    Its root is a table and column metadata view, not the native loader's migrated and
    validated model. Columns follow Python Unicode code-point filename order, and a
    sibling derivation overrides the inline derivation in this view, as in the native
    loader. Auxiliary files remain uninterpreted and recoverable.

    Fixtures: fixtures/tablespec/bundle.cases.json

22. Duplicate column names and malformed column wrappers fail with `TABLESPEC_COLUMN`.

    Fixtures: fixtures/tablespec/bundle.cases.json

23. `exportTableSpecBundle` returns the original file strings when unchanged. Column edits
    rewrite only the affected column files as JSON-compatible YAML, keeping unknown
    sibling fields and any shadowed inline derivation, and file names stay stable when
    column names change. Table edits rewrite only `table.yaml`; inline columns there are
    shadowed by the column files and stay preserved rather than being overwritten by the
    merged view.

    Fixtures: fixtures/tablespec/bundle.cases.json

24. Inserting or deleting a column without an explicit file mapping is rejected.

    Fixtures: fixtures/tablespec/bundle.cases.json

25. `exportTableSpec` rejects split input: flattening the metadata view would omit loader
    migrations and sidecar meaning.

    Fixtures: fixtures/tablespec/bundle.cases.json

26. A column file matches only when `.yaml` ends its name exactly, as in the native pathlib
    glob. A trailing line terminator or space makes the file an opaque sidecar; a line
    terminator inside the basename does not prevent matching. All supplied files remain
    recoverable.

    Fixtures: fixtures/tablespec/bundle.cases.json

## Native metadata

27. Column `format` and `fallback_formats` remain native metadata. Their documentation,
    parsing, rendering and constraint readings follow
    [CONTRACT-050](CONTRACT-050-format-separation.md); import does not promote the
    overloaded text to a core assertion.

    Fixtures: fixtures/tablespec/import.cases.json

28. Boolean, contextual-map and absent nullability are all accepted and kept as written.
    The checked-in native JSON Schema at commit 647e8e566ad78b864282ec65c0b0b2237aa63084
    omits booleans; the model-generated schema and native probes record the difference.
    Source input is not replaced with Pydantic's normalized output, and extra content that
    Pydantic may ignore is kept. The native oracles are not run by CI; the pinned commit is
    the evidence for the native schema.

    Fixtures: fixtures/tablespec/import.cases.json, fixtures/tablespec/export.cases.json

## Recorded evidence

Native evidence covers explicit table-name, description, primary-key and context-column
edits following two column renames. The pinned Pydantic model and split loader accept four
recovered repaired schemas and reject both unrepaired candidates because the old primary
key references a missing column. Four further recovered opaque-field cases preserve a
native rejection: the model forbids unknown table-level fields even though UMF retains
them exactly. Native rejection is not treated as preservation failure or as permission to
delete the unfamiliar content.

`tests/tablespec/table-edits.test.ts` and `scripts/tablespec-table-edits-oracle.py` bind
this evidence to the source fixture and captured native model and loader fingerprints;
results are in fixtures/tablespec/table-edits-oracle.json. The native oracles need a local
TableSpec environment and are not run in CI. The TableSpec Chromium script replays the
table-edit examples, the recoveries and the earlier monolithic and split checks, and
`scripts/tablespec-boundaries-oracle.py` checks the suffix boundaries of rule 26 against
the Python glob.

> **Relationship to UMF 0.10+ extensions:** new medallion transform and data-quality
> specifications use canonical UMF `0.10.0` with `umf.transform`
> ([CONTRACT-086](CONTRACT-086-transform.md)) and `umf.quality`
> ([CONTRACT-085](CONTRACT-085-quality.md)).
