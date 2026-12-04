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

A consumer that owns a workflow drives it with pure functions of explicit state. Each takes the exact definition bytes, the compile profile and one request document (JSON, encoded by the wrapper), recompiles, and returns `{ok: true, value}` or `{ok: false, findings}` as above. Nothing reads a clock or performs I/O: the consumer supplies every instant, ordinal, snapshot and observation, and stores what comes back. Request members are camelCase. Scalars travel as `{"type": "text" | "boolean" | "integer" | "duration" | "instant", "value": ...}`; integers are canonical decimal strings, durations use the definition's `elapsed` or `count` object with the same grammar (results use `{"kind": "count", "unit": "ns"}`), and instants are RFC 3339 text. Ordinals are nonnegative integers up to 2^53-1 (an integral float such as `10.0` is read as the integer).

| TypeScript | Python | Rust | Decides |
| --- | --- | --- | --- |
| `admitWorkflow` | `admit_workflow` | `admit_batch`, `retained_versions` | Admission of candidates from the workflow's complete history: `admitted`, `replace`, `duplicateRecord`, `duplicateEnrollment`, `active` or `reentryDenied`, plus the versions live enrollments still need. |
| `initialWorkflowRunState` | `initial_workflow_run_state` | `initial_run_state` | The run state a new enrollment starts with. |
| `snapshotWorkflowRunState` | `snapshot_workflow_run_state` | `snapshot_with_run_state` | Validates and merges record and run state. |
| `matchWorkflowGuard` | `match_workflow_guard` | `matching_guard` | The first due guard that matches a snapshot (`index`, `exit`), or null. |
| `selectWorkflowBranch` | `select_workflow_branch` | `branch_destination` | The successor of a branch step. |
| `prepareWorkflowSet` | `prepare_workflow_set` | `prepare_set` | The checked run-state update and successor of a set step, or the suppressing exit. |
| `prepareWorkflowEffect` | `prepare_workflow_effect` | `prepare_effect` | Effect intent (identity, body, digest, action revision, route) or the guard exit that suppresses it. |
| `compareWorkflowEffect` | `compare_workflow_effect` | `against_durable`, `permits_retry_of` | Replay classification (`sameBody`, `conflictingBody`, `differentIdentity`) of a proposed effect against the stored intent and, when asked, whether a retry is admitted. |
| `observeWorkflowEffect` | `observe_workflow_effect` | `resume_effect`, `begin_await`, `observe` | The await window's deadline and the resolution of each logged observation. |
| `registerWorkflowWait` | `register_workflow_wait` | `register_wait` | Evaluates a wait's guards once; returns the deadline and the durable registration, or the suppressing exit. |
| `resolveWorkflowWait` | `resolve_workflow_wait` | `resume_wait`, `resolve` | The event or deadline outcome of a registered wait from its call log. |
| `prepareWorkflowSuppression` | `prepare_workflow_suppression` | `suppression_write` | The declared suppression write for a typed event, or null. |
| `assessWorkflowEvidence` | `assess_workflow_evidence` | `Evidence::assess` | Whether recorded evidence is `current` or `stale` for the compiled definition. |

### What the consumer stores and sends back

Guards are decided once, when an intent or a wait is prepared. Later calls take the durable record that preparation returned and never re-evaluate guards or re-read the record, so a fact that changes after dispatch (a `hardBounce` flipping `blocked`) cannot make an in-flight effect's outcome unrecordable or re-key a registered wait.

- **Effects.** `prepareWorkflowEffect` evaluates entry, step and effect guards over the snapshot and fresh facts. Store the returned `identity`, `bodyDigest`, `action` and `actionRevision`. `compareWorkflowEffect` takes the proposed effect request as `current` and that stored record as `original`; a different action revision or action is a conflict. `observeWorkflowEffect` takes only the step, the durable intent time `at` and the ordered observations admitted so far; resend the whole log with each new observation and read its last resolution. The result's `deadline` is the intent time plus the effect timeout, or a `DEADLINE` finding at `/at` if that is beyond the last observable instant.
- **Waits.** `registerWorkflowWait` evaluates the guards and reads the correlation key from the record. Store the returned `registration` (step, enrollment, ordinal, `previous`, `registered`, captured `key`). `resolveWorkflowWait` takes that registration and the ordered calls so far, each with its watermark and the complete event set up to it, and returns one decision per call, the deadline and the conflicting event IDs. A call after the wait resolved is refused with `WAIT_RESOLVED`, as in Rust.
- A refused observation or call fails the whole request and names its index (`/observations/2/id`, `/calls/1`). Each call recompiles the definition from its bytes, and a wait call carries the whole event set, so request size grows with the log; requests over 8 MiB are refused with `LIMIT`.

### Request shapes and findings

Request objects are closed: an unknown member (a misspelled `terminalAt` or `enrollment`) is a `REQUEST` finding rather than being ignored, and a null optional member counts as absent. Finding `path` values are JSON Pointers into the request document (`/fresh/blocked`, `/snapshot/attempts`, `/observations/1/at`, `/calls/0/watermark`, `/registration/key`, `/current/...`, `/retry/outcome`); a few core findings name a whole member (`/history`) because the core does not report an index. Request encoding failures (a BigInt in JavaScript, NaN in Python) are `REQUEST` findings at the root. A panic in a decision is contained as an `INTERNAL` finding on native targets; the WASM build aborts on panic, so a panic there traps. An older WASM module or extension without the decision functions still serves inspect and compile; calling a decision function then throws `RUST_WORKFLOW_DECISIONS_MISSING`.

Not exposed: `prepare_intervention` (it needs two compiled definitions and a queued flag; operator cancel and repin custody stay with the consumer), `Intervention::against`, and the typed Rust handles (`EffectInvocation`, `EffectAwait`, `WaitRegistration`), which are replaced by the durable records and replayed logs above.

```python
profile = workflow.CORRELATED_PROFILE
enrollment = workflow.admit_workflow(source, profile, {
    "candidates": [{"record": "record-a", "enrollmentId": "one"}], "history": [], "now": "2026-01-01T00:00:00Z",
})["value"]["admissions"][0]["enrollment"]  # the consumer persists this pin
intent = workflow.prepare_workflow_effect(source, profile, {
    "step": "send", "entering": True, "enrollment": enrollment,
    "record": {"recipient": {"type": "text", "value": "sample"}, "body": {"type": "text", "value": "hello"}},
    "fresh": {"blocked": {"type": "boolean", "value": False}},
})["value"]  # store it, dispatch it yourself, then log what you observe:
observed = workflow.observe_workflow_effect(source, profile, {
    "step": "send", "at": "2026-01-01T00:00:00Z",
    "observations": [{"at": "2026-01-01T00:00:01Z", "kind": "outcome", "id": "accepted",
                      "output": {"type": "text", "value": "receipt"}}],
})  # resolutions[-1] names the next step; "deadline" is the window's end
```

## Conformance

Rust (`crates/umf-core-wire/tests/workflow_decisions.rs`), Python (`python/tests/test_workflow.py`), the Node addon (`tests/workflow-decisions-node.test.ts`, collected by `scripts/run-tests.ts`) and the browser WASM package (`scripts/workflow-browser.ts`, in Chromium) all run `crates/umf-core/tests/fixtures/workflow/decisions.json`: 165 decision cases and 8 compile cases over the reply fixture and its variants (result-mode, unawaited, run-state, base-profile with an absolute wait, a re-enrolling version 2, typed instant and duration fields, and a step-scope guard). Success cases compare the whole result and failure cases compare `code` and `path`. The expectations were written by hand from the semantics, with the Rust run only filling the compile cases; the Rust test asserts every hand-written expectation.

Covered: admission including `replace`, re-entry and conflicting version labels; guard, branch and set decisions over typed scalars; the effect timeout, the last observable second and the unreachable-deadline refusal; stale, record-only, wrong-key and wrong-domain events; ordinal, time and event-ID tie-breaks; conflicting and idempotent redelivery; replay, retry admission and action-revision conflicts; result-mode acceptance; run-state overflow; evidence staleness and closed evidence shapes; and request negatives (non-canonical integers, bad duration units, out-of-range ordinals and retry counts, unknown members and kinds, missing members, non-ASCII text). Not covered by vectors: duplicate JSON object keys (a host cannot express them in an object), oversized requests (a Rust test covers `LIMIT`) and panics.
