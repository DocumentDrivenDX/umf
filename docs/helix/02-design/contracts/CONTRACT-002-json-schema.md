---
ddx:
  id: CONTRACT-002
  type: contract
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: umf.architecture
      kind: informed_by
    - id: CONTRACT-001
      kind: informed_by
---

# CONTRACT-002: JSON Schema native extension

**Version:** 0.1.0. **Type:** schema/library. **Native dialect:** Draft 2020-12.

## Purpose

Implement JSON Schema import, typed access/edit and export without flattening
native keywords, numeric domains, annotations or resource references (FR-1/5/6/12/37).
This is the first native extension, not evidence for promoting native types to core.

## Scope and Boundaries

`umf.json-schema` 0.1.0 attaches to an element in the CONTRACT-001 envelope.
Its complete structural definition is
[the extension schema](../../../../spec/extensions/json-schema/schema.json).
The representation can retain all JSON values, including exact decimal tokens;
semantic validation and support evidence remain explicitly bounded below.

Every normative rule below carries a `Fixtures:` line (ADR-011 rule 3). Each case
id in those files starts with the numbers of the rules it covers. The cases call
the operations through the shared request dispatch as `json-schema/<operation>`.

1. Only the Draft 2020-12 dialect is interpreted. Other or mixed `$schema` dialects,
   unknown keywords/vocabularies, and numerics beyond the core runtime profile are
   retained, reported as incomplete understanding, and cannot be silently edited.

   Fixtures: fixtures/json-schema/import.cases.json, fixtures/json-schema/inspect.cases.json, fixtures/json-schema/export.cases.json, fixtures/json-schema/nodes.cases.json

2. No network lookup or referenced-schema flattening occurs.

   Fixtures: fixtures/json-schema/inspect.cases.json, fixtures/json-schema/export.cases.json

3. Pure native export returns the root schema; bundled resources remain separately
   exportable and must accompany the source if the root depends on them.

   Fixtures: fixtures/json-schema/export.cases.json

## Normative Surface

4. Payload: `{dialect,baseUri,root,resources}`. `dialect` is the Draft 2020-12 URI.
   `baseUri` is an absolute retrieval URI without a fragment. `resources` maps
   absolute retrieval URIs to native JSON trees. No implicit override or fetch occurs.

   Fixtures: fixtures/json-schema/import.cases.json

5. `root` must be a JSON object or boolean tree. Resources must also be schemas.

   Fixtures: fixtures/json-schema/import.cases.json

6. A native JSON tree is a tagged union: `kind:null`; `kind:boolean|string|number`
   with `value`; `kind:array` with `items`; or `kind:object` with `members`.
   Number values are strings matching JSON number syntax and emitted as number
   lexemes, not quoted strings. Other scalar values have their native type. Every
   container/scalar is tagged, so a native object that resembles an encoding node
   cannot collide with the representation.

   Fixtures: fixtures/json-schema/import.cases.json, fixtures/json-schema/export.cases.json

7. Unknown envelope/tree fields are retained by core but make native export unsafe
   because native JSON has no place for them.

   Fixtures: fixtures/json-schema/inspect.cases.json, fixtures/json-schema/export.cases.json

8. Unknown native keywords belong inside object members and survive native export.

   Fixtures: fixtures/json-schema/export.cases.json

9. `importJsonSchema(text, {id,baseUri,resources?})` creates one `schema` element in a
   `schema` module; document `id` is supplied by caller.

   Fixtures: fixtures/json-schema/import.cases.json

10. Import validates JSON syntax, resource URI shape, and known native schema structure
    while allowing explicit incomplete-preservation outcomes. Duplicate object keys
    fail before data loss.

    Fixtures: fixtures/json-schema/import.cases.json

11. `exportJsonSchema(document)` returns root schema JSON; `exportJsonSchemaResources`
    returns the exact URI-to-JSON resource map.

    Fixtures: fixtures/json-schema/export.cases.json

12. Both exports reject malformed structures and unknown representation fields rather
    than discard them. Uninterpreted native keywords/numerics may be exported
    unchanged with diagnostics available separately.

    Fixtures: fixtures/json-schema/export.cases.json

13. `jsonSchemaRegistry()` installs the package and trusted semantic inspector. This is a
    host API with no operation in the shared request dispatch, so the corpus has nothing
    to run for it.

    Fixtures: untested

14. `inspectJsonSchema(document)` returns normal validation diagnostics, including
    incomplete interpretation. Diagnostics report unknown keywords/dialects/vocabularies,
    unsupported validation numerics and unresolved/invalid compilation as applicable.

    Fixtures: fixtures/json-schema/inspect.cases.json

15. `getJsonSchemaNode(document,pointer)` reads a copied native tree node using a
    strict RFC 6901 pointer (empty string selects root).

    Fixtures: fixtures/json-schema/nodes.cases.json

16. `editJsonSchemaNode(document,pointer,replacementJSON)` replaces an existing node
    atomically, checks the whole result with the installed registry, and leaves
    source unchanged.

    Fixtures: fixtures/json-schema/nodes.cases.json

17. Incomplete interpretation anywhere blocks this first edit API under CONTRACT-001.

    Fixtures: fixtures/json-schema/nodes.cases.json

18. No implicit creation, append, URI rebasing or reference rewriting is allowed.

    Fixtures: fixtures/json-schema/nodes.cases.json

19. `walkJsonSchema(document)` enumerates schema positions using Draft 2020-12
    applicator rules, including definitions, properties, arrays and conditionals.
    It MUST NOT treat annotations, defaults, enum/const data or unknown keywords as
    subschemas.

    Fixtures: fixtures/json-schema/nodes.cases.json

20. Native references and identifiers remain inside the native tree. Core references
    MUST NOT substitute for `$ref`/`$dynamicRef` scope semantics.

    Fixtures: fixtures/json-schema/import.cases.json

## Precedence and Compatibility

21. Dialect and native resource identifiers govern native interpretation. Retrieval
    URIs are retained separately from `$id`; known references resolve only through
    explicit packaged resources and local schemas. Duplicate resource identities or
    unresolvable references prevent complete interpreted validation.

    Fixtures: fixtures/json-schema/inspect.cases.json

22. Compilation limitations produce warnings so preserved native meaning can still be
    exported.

    Fixtures: fixtures/json-schema/inspect.cases.json, fixtures/json-schema/export.cases.json

23. JSON object key ordering, whitespace and string escape spelling are not
    guaranteed; number lexemes are retained.

    Fixtures: fixtures/json-schema/export.cases.json

24. The generic numeric tree is extension-owned until an independent extension
    demonstrates shared semantics and a migration plan. This is a governance rule; it
    describes a condition for a future change and has no behaviour to run.

    Fixtures: untested

25. The core validator performs Draft 2020-12 metaschema checking and compilation for
    understood runtime-compatible inputs, with format assertions disabled. `format`
    therefore remains annotation-only. Content annotations are not decoded or enforced.
    Unknown native keywords and required vocabularies are not taken as evidence of
    semantic support. The validator is not a proof of universal schema equivalence;
    upstream expected vectors and preservation checks independently constrain the native
    round-trip claim. The shared request dispatch carries no prepared validator runtime,
    so `validatorCompile` and `validatorValidate` are not exercised by the corpus; the
    cases cover metaschema registration and inspection.

    Fixtures: fixtures/json-schema/inspect.cases.json

## Error Semantics

26. Invalid JSON, duplicate keys, malformed trees, resource URI errors, invalid known
    schema structure, and unsafe edits fail explicitly with `UmfError` or validation
    diagnostics. Missing edit paths return `JSON_SCHEMA_POINTER`.

    Fixtures: fixtures/json-schema/import.cases.json, fixtures/json-schema/nodes.cases.json

27. Unknown native semantics produce warnings/incomplete status; unknown
    *representation* fields block export to prevent loss.

    Fixtures: fixtures/json-schema/inspect.cases.json, fixtures/json-schema/export.cases.json

28. Failed compilation produces an incomplete `JSON_SCHEMA_COMPILE` warning.

    Fixtures: fixtures/json-schema/inspect.cases.json

29. Known metaschema violations remain errors, including when unknown keywords coexist.

    Fixtures: fixtures/json-schema/import.cases.json

30. Native number tokens avoid the CONTRACT-001 numeric value limit.

    Fixtures: fixtures/json-schema/import.cases.json

31. Input/tree bounds otherwise inherit CONTRACT-001, and number tokens do not bypass
    its structural/text limits. An import that exceeds the nesting depth fails with
    `LIMIT`.

    Fixtures: fixtures/json-schema/import.cases.json

## Examples

An object schema with a property whose minimum is `9007199254740993` imports
with that exact token as a number node. It can round-trip through YAML and native
JSON unchanged. Its installed JavaScript numeric validation is incomplete, so it
cannot be treated as a fully validated safe-edit target.

The upstream suite and authored fixtures live in `fixtures/json-schema/`, with
source revision and license recorded. Evidence must name tested dialect, suite
files, instance-vector results, and any validator limitations; preservation-only
cases cannot be counted as complete semantic validation.

## Validation Checklist

- [x] Native tree, dialect, resources, metadata access and edit boundaries defined.
- [x] Upstream round trips and expected vectors executed and failures recorded.
- [x] Browser native-adapter path executed.
- [ ] Further native dialects and exact-number semantic validator remain later work.

## Bundle and Evidence Profile

32. `exportJsonSchemaBundle(document)` is the complete interchange result: root schema,
    resource map, a retained source UMF document, and diagnostics. The source is required
    to preserve retrieval context and unrelated UMF semantics that native JSON Schema
    cannot express. Root-only export is a convenience and does not prove preservation
    of the whole UMF document.

    Fixtures: fixtures/json-schema/bundle.cases.json

33. The inspector conservatively reports observed validator limits for dynamic
    references, unevaluated keywords and prototype property names.

    Fixtures: fixtures/json-schema/inspect.cases.json

34. Unknown native dialects skip interpretation; unknown keywords still permit known
    metaschema checks but block complete interpretation.

    Fixtures: fixtures/json-schema/import.cases.json, fixtures/json-schema/inspect.cases.json

35. Unsafe numeric values retain exact tokens without claiming JavaScript semantic
    validation. No exact-number browser validator is implemented.

    Fixtures: fixtures/json-schema/inspect.cases.json, fixtures/json-schema/export.cases.json

### Recorded evidence

On 2026-09-20, all 384 cases / 1,301 vectors in 46 required root files at upstream
revision `ab079cc2bace029fdbb483be28a6ade526bcfbc2` have at least one independent
native expected-vector oracle passing before and after round trip. Python's exact
numeric/vocabulary profile and individual oracle failures are recorded under
`fixtures/json-schema/`; optional and proposal files were not executed. Chromium
148.0.7778.0 executed the native round-trip, edit and exact-number retention paths.
This evidence is bounded to that corpus, not universal semantic equivalence.
