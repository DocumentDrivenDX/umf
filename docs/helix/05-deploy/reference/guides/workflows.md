# Workflows

A workflow describes how an enrolled record moves through typed effects, guards, pauses and exits. It can carry typed run state and route on declared effect outcomes.

UMF 0.10.13 ships umf.workflow 0.1.0 for module-level declarations with core 0.10.0. The declaration retains the original JSON source. Preparation selects the umf.workflow/1 or umf.workflow.correlated/1 profile explicitly.

Both profiles support exact elapsed waits. The correlated profile can resolve a wait early from an eligible event. The follow-up reply fixture uses a 90-fixed-day window and tests cases including timeout and stale events.

Rust provides inspect_source and compile_source. The browser WASM SDK (`createWorkflowEngine`), the Node addon (`createWorkflowEngine` and the same functions as top-level exports) and the Python package `umf-core` (`umf.workflow`) expose inspection, compilation, elapsed-duration parsing and the pure decision functions described under Decision functions. No host reimplements workflow semantics. Consumers own runtime clocks, scheduling, effect dispatch and durable state.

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
- `create_workflow_engine()` returns an object with the same functions, like `createWorkflowEngine`.

## Decision functions

A consumer that owns a workflow drives it with pure functions of explicit state. Each takes the exact definition bytes, the compile profile and one request document (JSON, encoded by the wrapper), recompiles, and returns `{ok: true, value}` or `{ok: false, findings}` as above. Nothing reads a clock or performs I/O: the consumer supplies every instant, ordinal, snapshot and observation, and stores what comes back. Request members are camelCase. Scalars travel as `{"type": "text" | "boolean" | "integer" | "duration" | "instant", "value": ...}`; integers are canonical decimal strings, durations use the definition's `elapsed` or `count` object (results use `{"kind": "count", "unit": "ns"}`), and instants are RFC 3339 text.

| TypeScript | Python | Rust | Decides |
| --- | --- | --- | --- |
| `admitWorkflow` | `admit_workflow` | `admit_batch`, `retained_versions` | Admission of candidates from the workflow's complete history: `admitted`, `replace`, `duplicateRecord`, `duplicateEnrollment`, `active` or `reentryDenied`, plus the versions live enrollments still need. |
| `initialWorkflowRunState` | `initial_workflow_run_state` | `initial_run_state` | The run state a new enrollment starts with. |
| `snapshotWorkflowRunState` | `snapshot_workflow_run_state` | `snapshot_with_run_state` | Validates and merges record and run state. |
| `matchWorkflowGuard` | `match_workflow_guard` | `matching_guard` | The first due guard that matches a snapshot (`index`, `exit`), or null. |
| `selectWorkflowBranch` | `select_workflow_branch` | `branch_destination` | The successor of a branch step. |
| `prepareWorkflowSet` | `prepare_workflow_set` | `prepare_set` | The checked run-state update and successor of a set step, or the suppressing exit. |
| `prepareWorkflowEffect` | `prepare_workflow_effect` | `prepare_effect` | Effect intent (identity, body, digest, route) or the guard exit that suppresses it. |
| `compareWorkflowEffect` | `compare_workflow_effect` | `EffectInvocation::against`, `permits_retry` | Replay classification (`sameBody`, `conflictingBody`, `differentIdentity`) and, when asked, whether a retry is admitted. |
| `observeWorkflowEffect` | `observe_workflow_effect` | `begin_await`, `observe` | Resolution of an effect's await window from its observation log. |
| `resolveWorkflowWait` | `resolve_workflow_wait` | `register_wait`, `resolve` | The deadline, and the event or deadline outcome of a wait, from its call log. |
| `prepareWorkflowSuppression` | `prepare_workflow_suppression` | `suppression_write` | The declared suppression write for a typed event, or null. |
| `assessWorkflowEvidence` | `assess_workflow_evidence` | `Evidence::assess` | Whether recorded evidence is `current` or `stale` for the compiled definition. |

The Rust await window and wait registration are stateful. The wire functions keep no state between calls: `observeWorkflowEffect` takes the effect request, the durable intent time and the ordered observations admitted so far, and returns one resolution per observation; `resolveWorkflowWait` takes the registration inputs and the ordered resolution calls (each with its watermark and the complete event set up to it) and returns one decision per call, the deadline and the conflicting event IDs. The consumer appends the new observation or call to its log and sends the log again. A refused observation or call fails the whole request, and the finding paths name its index (`/observations/2/outcome`, `/calls/1/wait`). Replaying a call after the wait resolved is refused with `WAIT_RESOLVED`, exactly as in Rust. Ordinals are nonnegative integers up to 2^53-1.

Not exposed: `prepare_intervention` (it needs two compiled definitions and a queued flag; operator cancel and repin custody stay with the consumer), the `Intervention::against` replay check, and the typed Rust handles (`EffectInvocation`, `EffectAwait`, `WaitRegistration`), which are replaced by the replayed requests above. Admission `replace` results only occur when the definition declares `inFlight: reenroll`.

```python
profile = workflow.CORRELATED_PROFILE
enrollment = workflow.admit_workflow(source, profile, {
    "candidates": [{"record": "record-a", "enrollmentId": "one"}], "history": [], "now": "2026-01-01T00:00:00Z",
})["value"]["admissions"][0]["enrollment"]  # the consumer persists this pin
intent = workflow.prepare_workflow_effect(source, profile, {
    "step": "send", "entering": True, "enrollment": enrollment,
    "record": {"recipient": {"type": "text", "value": "sample"}, "body": {"type": "text", "value": "hello"}},
    "fresh": {"blocked": {"type": "boolean", "value": False}},
})  # dispatch it yourself, then feed what you observe back through observe_workflow_effect
```

## Conformance

Rust (`crates/umf-core-wire/tests/workflow_decisions.rs`), Python (`python/tests/test_workflow.py`), the Node addon (`bindings/core/node/tests/workflow-decisions.test.js`) and the browser WASM package (`scripts/workflow-browser.ts`, in Chromium) all run `crates/umf-core/tests/fixtures/workflow/decisions.json` over the reply fixture and its variants (result-mode, unawaited and run-state). The cases port the Rust suite: timeout and the last observable second, stale and record-only events, conflicting and idempotent redelivery, replay and retry admission, acceptance in result mode, run-state overflow and evidence staleness. Every host must return the identical result.
