# Workflows

A workflow describes how an enrolled record moves through typed effects, guards, pauses and exits. It can carry typed run state and route on declared effect outcomes.

UMF 0.10.13 ships umf.workflow 0.1.0 for module-level declarations with core 0.10.0. The declaration retains the original JSON source. Preparation selects the umf.workflow/1 or umf.workflow.correlated/1 profile explicitly.

Both profiles support exact elapsed waits. The correlated profile can resolve a wait early from an eligible event. The follow-up reply fixture uses a 90-fixed-day window and tests cases including timeout and stale events.

Rust provides inspect_source and compile_source. The browser WASM SDK exposes createWorkflowEngine for inspection, compilation and elapsed-duration parsing. The Python package `umf-core` exposes the same three operations as `umf.workflow` (see below). Consumers own runtime clocks, scheduling, effect dispatch and durable state.

## Python

`umf.workflow` calls the Rust core through the `umf-core` extension and implements no workflow semantics in Python. It mirrors the Node and WASM operations, with Python names and the same result shapes (`{"ok": True, "value": ...}` or `{"ok": False, "findings": [...]}`, camelCase members as in the TypeScript types):

```python
from umf import workflow

source = open("follow-up.json", "rb").read()  # the exact UTF-8 JSON source bytes
inspected = workflow.inspect_workflow(source)
prepared = workflow.compile_workflow(source, workflow.CORRELATED_PROFILE)  # or workflow.PROFILE
if prepared["ok"]:
    print(prepared["value"]["definitionDigest"])
duration = workflow.parse_elapsed_duration("PT2160H")  # nanoseconds as a decimal string
```

- `inspect_workflow(source)` keeps the source bytes exactly and reports findings with JSON Pointer paths; `complete` is false when findings remain.
- `compile_workflow(source, profile)` takes `umf.workflow/1` or `umf.workflow.correlated/1` explicitly and returns the id, version, entry, source and definition digests, lowered canonical JSON and effect revisions.
- `parse_elapsed_duration(token)` parses an exact elapsed duration; calendar units are refused.
- `create_workflow_engine()` returns an object with the same three functions, like `createWorkflowEngine`.

The Node, WASM and Python bindings expose only these operations. The Rust decision functions for admission, waits, event resolution and effect observation are not exposed to any binding, so Python consumers cannot call them. Tests in `python/tests/test_workflow.py` run the reply fixture through the same inspect, compile and duration cases as the Rust and browser suites.
