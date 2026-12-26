---
ddx:
  id: CONTRACT-051
  type: contract
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: CONTRACT-001
      kind: informed_by
    - id: CONTRACT-049
      kind: informed_by
    - id: umf.architecture
      kind: informed_by
---

# CONTRACT-051: Official Python consumers

**Type:** library. **Version:** Python package 0.8.0. **Status:** draft.

## Purpose

Give Python consumers official models and reusable support machinery while
keeping their extension definitions and execution semantics outside UMF core.

## Scope and Boundaries

Distribution `umf-core`, import namespace `umf`, resides under `python/src/umf/` in UMF.
The authored metamodel generates canonical `spec/core` JSON Schemas and Python
shapes; Pydantic MUST NOT create a competing definition (CONTRACT-080). No TableSpec import or JavaScript runtime is allowed.
Current Python validation MUST execute the shared generated current-core
constraint/domain program, including facets, keys, relationships, literals and
semantic references. The historical incomplete 0.8 subset is not the parity
target. Unknown interpretation still reports incomplete. Package version and
core document version are separate identities even when their numbers coincide.

## Normative Surface

| Surface | Contract |
| --- | --- |
| `Document.model_validate(mapping)` | Apply exact version's canonical structure and portable JSON admission; preserve unknown content; reject unsupported core versions and coercion. |
| `Document.to_dict()` / `checked_copy()` | Retain absent versus explicit null and unknown content. Copies MUST be isolated; checked_copy revalidates mutable state. |
| `Document.model_json_schema()` / `core_schema(version)` | Return canonical schema copies; default and only active core schema is 0.10.0. |
| `Element`, `Module`, `Reference`, `Vocabulary` | Pydantic access models; canonical Document admission is required before claiming document validity. |
| `read_document(text,format)` / `write_document(document,format)` | JSON or YAML 1.2 using the Python consumer text profile. Preserve data; reject duplicate keys, aliases, explicit tags, unsafe integers, negative zero and decimal parsing loss. |
| `read_json_value` / `write_json_value` | Same portable JSON boundary for consumer payloads. Exact larger numbers use explicit string carriers. |
| `with catalog_resource_profile():` | CONTRACT-001's explicit synchronous catalog resource scope. Inside the block, `read_json_value`, `read_document`, `write_json_value`, `write_document`, `Document.model_validate`, `Document.to_dict`, `validate_document` and `execute_adapter('ddd-json-schema-projection', 'inspectDdd', ...)` admit up to 1,000,000 values; validation may execute up to 50,000,000 constraint instructions instead of CONTRACT-080's ordinary 5,000,000, and other limits are unchanged. Larger input still refuses with `LIMIT`. The scope belongs to the code that entered it: its thread, its `contextvars` context and, under asyncio, its task. Tasks and threads started inside the block, and tasks that run while the block waits, keep the ordinary 100,000-value profile, during the block and after it. One exception: under a scheduler other than asyncio, a task that the caller explicitly runs in the caller's own context object shares the scope while the block is open. The caller's ordinary profile returns on success and failure. |
| `schema_validator(schema)` | Honor the declared built-in dialect (default Draft 2020-12); unknown dialects and nonlocal references refuse. |
| `Registry.register(Extension(...))` | Explicit id/version/scopes/schema and optional semantic callback. Reject duplicate registration and nonlocal schema references; no implicit code or network loading. |
| `validate_document(document,registry)` | Return valid, complete and diagnostics with code/path/message/severity. valid means checked rules passed; complete requires no unknown/unchecked content. Callbacks receive copied payload/context. |

The Python consumer text profile is separate from the tagged binary64 encoding
admitted at the core boundary under owner decision (item 54).

Unknown core and extension content MUST remain serializable. Unsupported semantic
surfaces MUST emit warnings; unknown versions MUST NOT silently choose a fallback.
Schema resources MUST be included in both source and wheel distributions.

## Precedence and Compatibility

Core schemas remain structural authority across languages. Consumer extension
schemas and callbacks are explicitly registered at exact versions. A consumer
MUST qualify the semantic subset it implements; structural validity alone MUST
NOT authorize pipeline execution of uninterpreted relevant properties.
Legacy migration and recovery remain consumer operations, using shared machinery.
No npm publication is required for a Python consumer. No PyPI publication claim
follows from a built wheel.

## Error Semantics

Malformed portable values or schema failures raise ValueError (Pydantic validation
errors included). `validate_document` raises a coded `UmfCoreError` (a
`ValueError`) when a value cannot be admitted, as CONTRACT-001 specifies; it
returns a report only for an admitted value. Missing extension registrations
retain content with UNKNOWN_EXTENSION warnings. Callback failures become
VALIDATOR_FAILURE errors, never success. Unknown semantic properties make
complete false. Revalidation failure leaves caller-owned source data unchanged.

## Examples

```python
from umf import Document, validate_document
source = Document.model_validate({"umf": "0.8.0", "id": "orders",
                                  "vocabularies": {}, "modules": []})
assert validate_document(source).complete
assert source.to_dict()["id"] == "orders"
```
