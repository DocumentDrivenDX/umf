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
    print(prepared["value"]["sourceDigest"])  # what an enrollment pins; loweredDigest is what evidence names
duration = workflow.parse_elapsed_duration("PT2160H")  # nanoseconds as a decimal string
```

- `inspect_workflow(source)` keeps the source bytes exactly and reports findings with JSON Pointer paths; `complete` is false when findings remain.
- `compile_workflow(source, profile)` takes `umf.workflow/1` or `umf.workflow.correlated/1` explicitly and returns the id, version, entry, the source digest, the lowered digest, lowered canonical JSON, effect revisions and `steps` (each step's `id`, `kind`, ordinary `successors` in declaration order and, for an exit, its `disposition`; a due guard can additionally send any non-suppressed step to a `suppressed` exit, which is not listed). Hosts need not parse `loweredSource` to walk the graph.
- `parse_elapsed_duration(token)` parses an exact elapsed duration; calendar units are refused.
- `create_workflow_engine()` returns an object with the same functions, like `createWorkflowEngine`.

## Decision functions

A consumer that owns a workflow drives it with pure functions of explicit state. Each takes the exact definition bytes, the compile profile and one request document (JSON, encoded by the wrapper), recompiles, and returns `{ok: true, value}` or `{ok: false, findings}` as above. Nothing reads a clock or performs I/O: the consumer supplies every instant, ordinal, snapshot and observation, and stores what comes back. Request members are camelCase. Scalars travel as `{"type": "text" | "boolean" | "integer" | "duration" | "instant", "value": ...}`; integers are canonical decimal strings, durations use the definition's `elapsed` or `count` object with the same grammar (results use `{"kind": "count", "unit": "ns"}`), and instants are RFC 3339 text. Ordinals are nonnegative integers up to 2^53-1 (an integral float such as `10.0` is read as the integer).

| TypeScript | Python | Rust | Decides |
| --- | --- | --- | --- |
| `admitWorkflow` | `admit_workflow` | `admit_batch`, `retained_versions` | Admission of candidates from the workflow's complete history: `admitted`, `replace`, `duplicateRecord`, `duplicateEnrollment`, `active` or `reentryDenied`, plus the versions live enrollments still need. |
| `initialWorkflowRunState` | `initial_workflow_run_state` | `initial_run_state` | The run state a new enrollment starts with. Its request is empty; any member is a `REQUEST` finding. |
| `snapshotWorkflowRunState` | `snapshot_workflow_run_state` | `snapshot_with_run_state` | Validates and merges record and run state. |
| `matchWorkflowGuard` | `match_workflow_guard` | `matching_guard` | The first due guard that matches a snapshot (`index`, `exit`), or null. |
| `selectWorkflowBranch` | `select_workflow_branch` | `branch_destination` | The successor of a branch step. |
| `prepareWorkflowSet` | `prepare_workflow_set` | `prepare_set` | The checked run-state update and successor of a set step, or the suppressing exit. |
| `prepareWorkflowEffect` | `prepare_workflow_effect` | `prepare_effect` | Effect intent (identity, body, digest, action revision, route) or the guard exit that suppresses it. |
| `compareWorkflowEffect` | `compare_workflow_effect` | `against_durable`, `permits_retry_of` | Replay classification (`sameBody`, `conflictingBody`, `differentIdentity`) of a proposed effect against the stored intent and, when asked, whether a retry is admitted. |
| `observeWorkflowEffect` | `observe_workflow_effect` | `resume_effect`, `begin_await`, `observe` | The await window's deadline and the resolution of each logged observation. |
| `registerWorkflowWait` | `register_workflow_wait` | `register_wait` | Evaluates a wait's guards once; returns the deadline and the durable registration, or the suppressing exit. |
| `resolveWorkflowWait` | `resolve_workflow_wait` | `resume_wait`, `resolve` | The event or deadline outcome of a registered wait from its call log. |
| `checkWorkflowEffectOutcome` | `check_workflow_effect_outcome` | `resume_effect`, `outcome_destination` | Type-checks a reported outcome of an effect, including an unawaited one, and names its route (`next`, null for an unawaited effect). |
| `prepareWorkflowIntervention` | `prepare_workflow_intervention` | `prepare_intervention` | An operator `cancel`, or a queued-only `repin` to another version of the same workflow, as the durable intervention record to store. The target version travels in the request as its exact source text and profile. |
| `compareWorkflowIntervention` | `compare_workflow_intervention` | `Intervention::against` | Whether a proposed intervention replays the stored one (`sameBody`), conflicts with it (`conflictingBody`) or is another intervention (`differentIdentity`). |
| `prepareWorkflowSuppression` | `prepare_workflow_suppression` | `suppression_write` | The declared suppression write for a typed event, or null. |
| `assessWorkflowEvidence` | `assess_workflow_evidence` | `Evidence::assess` | Whether recorded evidence is `current` or `stale` for the compiled definition. |

### What the consumer stores and sends back

Guards are decided once, when an intent or a wait is prepared. Later calls take the durable record that preparation returned and never re-evaluate guards or re-read the record, so a fact that changes after dispatch (a `hardBounce` flipping `blocked`) cannot make an in-flight effect's outcome unrecordable or re-key a registered wait.

- **Pins.** An enrollment pin names the exact source: `sourceDigest` is the digest of the source bytes (`PreparedWorkflow.sourceDigest`), and it is the only digest a pin carries, in requests and in the pins and `retainedVersions` that results return. `definitionDigest` is the digest of the lowered definition in compile results (also returned as `loweredDigest`) and in evidence; it is never a pin member, and a pin that carries it is a `REQUEST` finding at `/…/definitionDigest` that says so. A pin whose `sourceDigest` is another version's, or compile's lowered digest, is refused with `PIN`. Every function that resumes durable state (`prepareWorkflowEffect`, `observeWorkflowEffect`, `checkWorkflowEffectOutcome`, `registerWorkflowWait`, `resolveWorkflowWait`, `prepareWorkflowIntervention`) verifies the pin against the supplied definition, so state prepared under one version is never resumed under another.
- **Durable records.** The effect intent (`durable`), the wait `registration` and the intervention record each carry a `format` tag (`umf.workflow.intent/1`, `umf.workflow.wait-registration/1`, `umf.workflow.intervention/1`) and a `digest`, the SHA-256 of the record's other members in a fixed order as compact JSON (the member order is documented on the record types). Store each record verbatim, including both. A later call refuses an unknown `format` with `FORMAT` (checked first, so a record of a future format is not read as a malformed one; `compareWorkflowEffect` and `compareWorkflowIntervention` also decode the stored `original` before the proposed `current`, so a stale record is reported as `/original/...` even when `current` is also wrong) and a record whose members no longer match its `digest` with `INTEGRITY`. This catches corruption, a hand-edited ordinal or `registered` instant, and an identity re-encoded under a different format, which would otherwise read as a new effect. It does not authenticate the store: whoever can rewrite a record can recompute its digest. A change to the intent identity encoding or a record layout takes a new format id; a host holding records of an old format must re-prepare them. Records prepared before these tags existed carry neither and are refused (`REQUEST` at `/…/format`): re-prepare the intent (its identity is unchanged, so replay is unaffected) or the registration.
- **Effects.** `prepareWorkflowEffect` evaluates entry, step and effect guards over the snapshot and fresh facts. For a workflow with run state, `record` is the merged snapshot (record fields plus every run-state value, as `snapshotWorkflowRunState` returns it); run-state findings point into it, for example `STATE` at `/record/attempts` (`/current/record/attempts` from `compareWorkflowEffect`). Store the returned `durable` record. `compareWorkflowEffect` takes the proposed effect request as `current` and that stored record as `original`; a different action revision or action is a conflict. `observeWorkflowEffect` takes the step, the durable intent time `at`, the intent's `enrollment` and the ordered observations admitted so far; resend the whole log with each new observation and read its last resolution. The result's `deadline` is the intent time plus the effect timeout, or a `DEADLINE` finding at `/at` if that is beyond the last observable instant. `checkWorkflowEffectOutcome` type-checks a reported outcome without a window, which is the only check an unawaited effect's outcome gets. Like `observeWorkflowEffect` it refuses the engine-timeout outcome (`OUTCOME` at `/outcome`): only the deadline produces it, so a host that reports one itself would be routing a timeout the engine never decided. `observeWorkflowEffect` ties no observation to the specific intent: it has no durable record, so any pin of the supplied definition passes. Hosts that need the observation bound to one intent keep the `durable` record's identity with the log.
- **Waits.** `registerWorkflowWait` evaluates the guards and reads the correlation key from the record (the merged snapshot for run-state workflows). Store the returned `registration`. `resolveWorkflowWait` takes it and the ordered calls so far, each with its watermark and the complete event set up to it, and returns one decision per call, the deadline and the conflicting event IDs. The stored key's type must equal the declared event `keyType` (`KEY` at `/registration/key` otherwise). A call after the wait resolved is refused with `WAIT_RESOLVED`, as in Rust.
- **Interventions.** `prepareWorkflowIntervention` takes `{id, enrollment, queued, target?}`: `id` is `name@record`, `queued` is true only before entry has started, and `target` is `{source, profile}` with the other version's exact source text. Without a target the request is a cancel. A target that does not compile is reported at `/target/source`. `source` is text because a definition is JSON and compile refuses anything that is not UTF-8 (`SOURCE`), so no valid definition is lost by sending it as a string; the digest is still of the exact characters sent (line endings included). A definition that does not declare the requested disposition (`cancel` without a target, `repin` with one) is an `INTERVENTION` finding at `/target`, the member whose presence selects the disposition (absent for a cancel). Store the returned record; `compareWorkflowIntervention` classifies a later request against it. Authorization and atomic custody stay with the consumer.
- A refused observation or call fails the whole request and names its index (`/observations/2/id`, `/calls/1`, `/calls/0/events/3/id`). Each call recompiles the definition from its bytes, and requests over 8 MiB are refused with `LIMIT`.
- **Long waits.** Every call carries the complete event set up to its watermark. The wait's only state across calls is whether it has resolved and the set of conflicting event IDs; with complete sets (each call's events a superset of the previous call's, watermarks not decreasing) the larger set recomputes every conflict, so a host that has seen only `pending` for its earlier calls may send just the latest call (`calls: [{watermark, events}]` with every event so far) instead of the whole log. The decision, the deadline and `conflictingEventIds` are then the full log's last ones; vectors with three-call and deadline logs check this. The equivalence depends on completeness: the engine remembers a conflict from an earlier call, so a call that omits an event an earlier call saw can lose it (a vector shows a latest call alone resolving on an event the full log had excluded as conflicting). Stop at the first non-pending decision; a host that did not read an earlier call's decision should send the whole log, because an earlier call may have resolved the wait.

### Request shapes and findings

Request objects are closed: an unknown member (a misspelled `terminalAt` or `enrollment`) is a `REQUEST` finding rather than being ignored, and a null optional member counts as absent. Finding `path` values are JSON Pointers into the request document (`/fresh/blocked`, `/snapshot/attempts`, `/observations/1/at`, `/calls/0/watermark`, `/registration/key`, `/current/...`, `/retry/outcome`); a few core findings name a whole member (`/history`) because the core does not report an index. Request encoding failures (a BigInt in JavaScript, NaN in Python) are `REQUEST` findings at the root. A panic in a decision is contained as an `INTERNAL` finding on native targets; the WASM build aborts on panic, so a panic there traps. An older WASM module or extension without the decision functions still serves inspect and compile; calling a decision function then throws `RUST_WORKFLOW_DECISIONS_MISSING`.

Not exposed: the typed Rust handles (`EffectInvocation`, `EffectAwait`, `WaitRegistration`), which are replaced by the durable records and replayed logs above.

```python
profile = workflow.CORRELATED_PROFILE
enrollment = workflow.admit_workflow(source, profile, {
    "candidates": [{"record": "record-a", "enrollmentId": "one"}], "history": [], "now": "2026-01-01T00:00:00Z",
})["value"]["admissions"][0]["enrollment"]  # the consumer persists this pin
intent = workflow.prepare_workflow_effect(source, profile, {
    "step": "send", "entering": True, "enrollment": enrollment,
    "record": {"recipient": {"type": "text", "value": "sample"}, "body": {"type": "text", "value": "hello"}},
    "fresh": {"blocked": {"type": "boolean", "value": False}},
})["value"]  # store intent["durable"], dispatch it yourself, then log what you observe:
observed = workflow.observe_workflow_effect(source, profile, {
    "step": "send", "at": "2026-01-01T00:00:00Z", "enrollment": enrollment,
    "observations": [{"at": "2026-01-01T00:00:01Z", "kind": "outcome", "id": "accepted",
                      "output": {"type": "text", "value": "receipt"}}],
})  # resolutions[-1] names the next step; "deadline" is the window's end
```

## Conformance

Rust (`crates/umf-core-wire/tests/workflow_decisions.rs`), Python (`python/tests/test_workflow.py`), the Node addon (`tests/workflow-decisions-node.test.ts`, collected by `scripts/run-tests.ts`) and the browser WASM package (`scripts/workflow-browser.ts`, in Chromium) all run `crates/umf-core/tests/fixtures/workflow/decisions.json`: 224 decision cases and 8 compile cases over the reply fixture and its variants (result-mode, unawaited, run-state, base-profile with an absolute wait, a re-enrolling version 2, typed instant and duration fields, a step-scope guard and an integer-keyed event). Success cases compare the whole result and failure cases compare `code` and `path`. The expectations were written by hand from the semantics, with the Rust run only filling the original compile cases; the Rust test asserts every hand-written expectation. The cases added for the pin, record-integrity, run-state, key-type, intervention and outcome behavior were derived independently of the Rust output: digests with `hashlib` over the documented compact JSON, enrollment digests with `sha256` of the fixture bytes, step summaries by a Python walk of the source definitions, and findings and paths from the documented rules.

Covered: admission including `replace`, re-entry and conflicting version labels; guard, branch and set decisions over typed scalars; the effect timeout, the last observable second and the unreachable-deadline refusal; stale, record-only, wrong-key and wrong-domain events; ordinal, time and event-ID tie-breaks; conflicting and idempotent redelivery; replay, retry admission and action-revision conflicts; result-mode acceptance; run-state overflow; evidence staleness and closed evidence shapes; run-state findings inside the request's `record`, the enrollment pin on observation and outcome checks, record format and integrity refusals, key-type mismatches, interventions (cancel, repin, replay and conflict) and outcome type checks, and request negatives (non-canonical integers, bad duration units, out-of-range ordinals and retry counts, unknown members and kinds, missing members, non-ASCII text). Not covered by vectors: duplicate JSON object keys (a host cannot express them in an object), oversized requests (a Rust test covers `LIMIT`) and panics.
