# SPDX-License-Identifier: MIT OR Apache-2.0
"""Python bridge for UMF workflow declarations (``umf.workflow`` 0.1.0, CONTRACT-910).

Every operation runs in the shared Rust core and mirrors the Node and browser WASM
bindings: inspection, profile-selected compilation, elapsed-duration parsing and the
pure decision functions (admission, guards and branches, run state, effect intent,
replay and outcomes, wait resolution, operator interventions, suppression writes and
evidence assessment).
Python adds no workflow semantics. Results keep the binding's ``{"ok": ...}`` shape
and its camelCase member names.

The consumer owns clocks, scheduling, effect dispatch and durable state. Each
decision function takes the exact definition bytes, the compile profile and one
request document, and returns the decision; explicit state goes in and comes back
out, and nothing reads a clock or performs I/O. Stateful Rust values (the effect
await window and the wait registration) are rebuilt on every call and driven
through the observation or call log the request supplies.
"""

from __future__ import annotations

import json
from typing import (
    Final,
    Generic,
    Literal,
    NotRequired,
    TypeAlias,
    TypedDict,
    TypeVar,
    cast,
)

from . import _rust

_T = TypeVar("_T")

WorkflowProfile: TypeAlias = Literal["umf.workflow/1", "umf.workflow.correlated/1"]

PROFILE: Final = "umf.workflow/1"
CORRELATED_PROFILE: Final = "umf.workflow.correlated/1"
ELAPSED_DURATION_PROFILE: Final = "umf.exact-duration/1"


class WorkflowFinding(TypedDict):
    code: str
    path: str
    message: str


class WorkflowInspection(TypedDict):
    source: str
    complete: bool
    findings: list[WorkflowFinding]


class WorkflowStep(TypedDict):
    """One declared step: its kind, ordinary successors and, for an exit, its disposition.

    ``successors`` lists outcome routes, branch cases then ``else``, a wait's timeout then
    its event successor, or a set's or unawaited effect's ``next``, in declaration order
    without repeats. Guard exits are not listed: a due guard can additionally send any
    non-suppressed step to a ``suppressed`` exit.
    """

    id: str
    kind: Literal["effect", "wait", "branch", "set", "exit"]
    successors: list[str]
    disposition: str | None


class PreparedWorkflow(TypedDict):
    id: str
    version: str
    profile: WorkflowProfile
    entry: str
    # SHA-256 of the exact source bytes. This is the digest an enrollment pins.
    sourceDigest: str
    # SHA-256 of the lowered canonical definition. Evidence names this digest.
    # ``loweredDigest`` is the unambiguous name; ``definitionDigest`` is the same value
    # under its original name. Do not put either in an enrollment pin.
    definitionDigest: str
    loweredDigest: str
    loweredSource: str
    effectRevisions: list[list[str]]
    steps: list[WorkflowStep]


class ElapsedDuration(TypedDict):
    profile: Literal["umf.exact-duration/1"]
    originalText: str
    nanoseconds: str


class TextScalar(TypedDict):
    type: Literal["text"]
    value: str


class BooleanScalar(TypedDict):
    type: Literal["boolean"]
    value: bool


class IntegerScalar(TypedDict):
    """``value`` is a canonical signed 128-bit decimal string."""

    type: Literal["integer"]
    value: str


class ElapsedDurationValue(TypedDict):
    kind: Literal["elapsed"]
    text: str


class CountDurationValue(TypedDict):
    kind: Literal["count"]
    count: str
    unit: Literal["ns", "us", "ms", "s", "min", "h", "fixed-day", "fixed-week"]


class DurationScalar(TypedDict):
    type: Literal["duration"]
    value: ElapsedDurationValue | CountDurationValue


class InstantScalar(TypedDict):
    """``value`` is RFC 3339 text; results return the original spelling."""

    type: Literal["instant"]
    value: str


WorkflowScalar: TypeAlias = (
    TextScalar | BooleanScalar | IntegerScalar | DurationScalar | InstantScalar
)
WorkflowRecord: TypeAlias = dict[str, WorkflowScalar]


class WorkflowEnrollment(TypedDict):
    """The exact pinned definition and identity of one enrollment.

    ``sourceDigest`` is the digest of the exact source bytes (``PreparedWorkflow``
    ``sourceDigest``). ``definitionDigest`` is its original name, not the lowered digest
    that compile returns under that name; results carry both with equal values, and a
    request may carry either or both (equal).
    """

    workflow: str
    version: str
    sourceDigest: str
    definitionDigest: NotRequired[str]
    record: str
    id: str


class AdmissionCandidate(TypedDict):
    record: str
    enrollmentId: str


class AdmissionHistory(TypedDict):
    enrollment: WorkflowEnrollment
    # Absent or None denotes an active enrollment.
    terminalAt: NotRequired[str | None]


class AdmitRequest(TypedDict):
    candidates: list[AdmissionCandidate]
    history: list[AdmissionHistory]
    now: str


class AdmittedAdmission(TypedDict):
    kind: Literal["admitted"]
    enrollment: WorkflowEnrollment


class ReplaceAdmission(TypedDict):
    kind: Literal["replace"]
    previous: WorkflowEnrollment
    next: WorkflowEnrollment


class PlainAdmission(TypedDict):
    kind: Literal["duplicateRecord", "duplicateEnrollment", "active", "reentryDenied"]


WorkflowAdmission: TypeAlias = AdmittedAdmission | ReplaceAdmission | PlainAdmission


class RetainedVersion(TypedDict):
    version: str
    sourceDigest: str
    # The same value, under its original name.
    definitionDigest: str


class AdmitResult(TypedDict):
    admissions: list[WorkflowAdmission]
    retainedVersions: list[RetainedVersion]


class RunStateRequest(TypedDict):
    record: WorkflowRecord
    runState: NotRequired[WorkflowRecord]


class InitialRunStateRequest(TypedDict):
    """Empty: any member is a ``REQUEST`` finding."""


class InitialRunState(TypedDict):
    runState: WorkflowRecord


class RunStateSnapshot(TypedDict):
    snapshot: WorkflowRecord


class GuardRequest(TypedDict):
    step: str
    entering: bool
    snapshot: WorkflowRecord
    fresh: NotRequired[WorkflowRecord]


class GuardMatch(TypedDict):
    index: int
    exit: str


class GuardResult(TypedDict):
    match: GuardMatch | None


class StepRequest(TypedDict):
    step: str
    entering: bool
    snapshot: WorkflowRecord


class BranchResult(TypedDict):
    next: str


class SuppressedStep(TypedDict):
    kind: Literal["suppressed"]
    exit: str


class SetUpdate(TypedDict):
    kind: Literal["update"]
    target: str
    value: WorkflowScalar
    next: str


SetResult: TypeAlias = SuppressedStep | SetUpdate


class EffectRequest(TypedDict):
    """``record`` is the record snapshot; for a workflow with run state it is the merged
    snapshot (record fields plus every run-state value, as ``snapshot_workflow_run_state``
    returns it), and findings about run-state values point into it (``/record/<id>``)."""

    step: str
    entering: bool
    record: WorkflowRecord
    # The effect facts the definition declares; omit when it declares none.
    fresh: NotRequired[WorkflowRecord]
    enrollment: WorkflowEnrollment


class EffectInvocation(TypedDict):
    kind: Literal["invocation"]
    effect: str
    action: str
    actionRevision: str
    awaitMode: Literal["none", "accepted", "result"]
    idempotencyEnforcement: Literal["provider", "ledger", "provider-and-ledger"]
    identity: str
    body: WorkflowRecord
    bodyDigest: str
    dispatchDestination: str | None
    # The record to store: send it back as ``original`` to ``compare_workflow_effect``.
    durable: DurableIntent


EffectIntent: TypeAlias = SuppressedStep | EffectInvocation


class RetryQuestion(TypedDict):
    outcome: str
    retriesSoFar: int
    reconciled: bool
    wasAccepted: bool


class DurableIntent(TypedDict):
    """The ``durable`` record ``prepare_workflow_effect`` returned; store it verbatim.

    ``format`` is ``umf.workflow.intent/1`` and ``digest`` the SHA-256 of
    ``[format, identity, bodyDigest, action, actionRevision]`` as compact JSON; an
    unknown format is a ``FORMAT`` finding and a mismatched digest an ``INTEGRITY``
    finding. The digest detects corruption, it does not authenticate storage.
    """

    format: Literal["umf.workflow.intent/1"]
    identity: str
    bodyDigest: str
    action: str
    actionRevision: str
    digest: str


class CompareEffectRequest(TypedDict):
    current: EffectRequest
    original: DurableIntent
    retry: NotRequired[RetryQuestion]


class EffectComparison(TypedDict):
    replay: Literal["differentIdentity", "sameBody", "conflictingBody"]
    permitsRetry: bool | None


class OutcomeObservation(TypedDict):
    at: str
    kind: Literal["outcome"]
    id: str
    output: WorkflowScalar


class SignalObservation(TypedDict):
    at: str
    kind: Literal["acceptance", "watermark"]


EffectObservation: TypeAlias = OutcomeObservation | SignalObservation


class ObserveEffectRequest(TypedDict):
    """``at`` is the durable intent time and ``enrollment`` the pin the intent was prepared
    under (a pin of another definition is a ``PIN`` finding). No guard is re-evaluated."""

    step: str
    at: str
    enrollment: WorkflowEnrollment
    observations: list[EffectObservation]


class WaitDeadline(TypedDict):
    utcSeconds: str
    fractionalDigits: str


class PendingEffect(TypedDict):
    status: Literal["pending", "late"]


class ResolvedEffect(TypedDict):
    status: Literal["resolved"]
    outcome: str
    next: str
    wasAccepted: bool


EffectResolution: TypeAlias = PendingEffect | ResolvedEffect


class ObservedEffect(TypedDict):
    deadline: WaitDeadline
    resolutions: list[EffectResolution]


class WaitEvent(TypedDict):
    kind: str
    id: str
    key: WorkflowScalar
    enrollment: WorkflowEnrollment | None
    at: str
    ordinal: int


class WaitCall(TypedDict):
    watermark: str
    events: list[WaitEvent]


class RegisterWaitRequest(TypedDict):
    """For a workflow with run state, ``record`` is the merged snapshot."""

    step: str
    entering: bool
    record: WorkflowRecord
    enrollment: WorkflowEnrollment
    ordinal: int
    previous: str
    registered: str


class WaitRegistration(TypedDict):
    """The durable record of a registered wait; store it verbatim and send it back to
    ``resolve_workflow_wait``.

    ``format`` is ``umf.workflow.wait-registration/1``. ``digest`` is the SHA-256 of
    ``[format, step, [workflow, version, sourceDigest, record, id], ordinal, previous,
    registered, key]`` as compact JSON, where ``key`` is null or ``[type, canonical]``;
    an unknown format is a ``FORMAT`` finding and a mismatched digest an ``INTEGRITY``
    finding.
    """

    format: Literal["umf.workflow.wait-registration/1"]
    step: str
    enrollment: WorkflowEnrollment
    ordinal: int
    previous: str
    registered: str
    key: WorkflowScalar | None
    digest: str


class RegisteredWaitValue(TypedDict):
    kind: Literal["registered"]
    deadline: WaitDeadline
    registration: WaitRegistration


RegisteredWait: TypeAlias = SuppressedStep | RegisteredWaitValue


class ResolveWaitRequest(TypedDict):
    registration: WaitRegistration
    calls: list[WaitCall]


class PendingWait(TypedDict):
    status: Literal["pending"]


class EventWait(TypedDict):
    status: Literal["event"]
    id: str
    next: str


class DeadlineWait(TypedDict):
    status: Literal["deadline"]
    next: str


WaitDecision: TypeAlias = PendingWait | EventWait | DeadlineWait


class ResolvedWait(TypedDict):
    deadline: WaitDeadline
    decisions: list[WaitDecision]
    conflictingEventIds: list[str]


class EffectOutcomeRequest(TypedDict):
    """The reported ``outcome`` of an effect and its typed ``output``."""

    step: str
    enrollment: WorkflowEnrollment
    outcome: str
    output: WorkflowScalar


class EffectOutcomeRoute(TypedDict):
    """``next`` is null for an unawaited effect, which has no outcome routes."""

    next: str | None


class InterventionTarget(TypedDict):
    """The other version's exact definition text and its compile profile."""

    source: str
    profile: WorkflowProfile


class InterventionRequest(TypedDict):
    """``id`` is ``name@record``; ``queued`` is true only before entry has started. With a
    ``target`` the request is a repin; without one it is a cancel."""

    id: str
    enrollment: WorkflowEnrollment
    queued: bool
    target: NotRequired[InterventionTarget | None]


class Intervention(TypedDict):
    """The durable intervention record; store it verbatim.

    ``format`` is ``umf.workflow.intervention/1`` and ``digest`` the SHA-256 of ``[format,
    id, kind, [workflow, version, sourceDigest, record, id], target]`` as compact JSON,
    with ``target`` null or the same five-part array.
    """

    format: Literal["umf.workflow.intervention/1"]
    id: str
    kind: Literal["cancel", "repin"]
    original: WorkflowEnrollment
    target: WorkflowEnrollment | None
    digest: str


class CompareInterventionRequest(TypedDict):
    current: InterventionRequest
    original: Intervention


class InterventionComparison(TypedDict):
    replay: Literal["differentIdentity", "sameBody", "conflictingBody"]


class SuppressionRequest(TypedDict):
    event: str
    key: WorkflowScalar


class SuppressionWrite(TypedDict):
    store: str
    scope: str
    fact: str
    reason: str
    key: WorkflowScalar
    maxStaleness: DurationScalar


class SuppressionResult(TypedDict):
    write: SuppressionWrite | None


class EvidenceOutcome(TypedDict):
    status: Literal["passed", "failed", "inconclusive"]
    counterexample: NotRequired[str]
    reason: NotRequired[str]


class WorkflowEvidence(TypedDict):
    """The serialized ``umf.workflow.evidence/1`` record."""

    profile: Literal["umf.workflow.evidence/1"]
    property: str
    kind: Literal[
        "static-check",
        "bounded-model-check",
        "differential-test",
        "mutation-control",
        "runtime-run",
    ]
    tool: str
    toolVersion: str
    definitionProfile: WorkflowProfile
    definitionDigest: str
    bounds: str
    assumptions: list[str]
    outcome: EvidenceOutcome


class EvidenceAssessment(TypedDict):
    status: Literal["current", "stale"]
    outcome: EvidenceOutcome


class WorkflowResult(TypedDict, Generic[_T]):
    """``ok`` is true with ``value`` present, or false with ``findings`` present."""

    ok: bool
    value: NotRequired[_T]
    findings: NotRequired[list[WorkflowFinding]]


def inspect_workflow(source: bytes) -> WorkflowResult[WorkflowInspection]:
    """Inspect the exact UTF-8 JSON source bytes; ``complete`` is false when findings remain."""
    return cast(
        "WorkflowResult[WorkflowInspection]",
        json.loads(_rust._rust_core.inspect_workflow_json(bytes(source))),
    )


def compile_workflow(source: bytes, profile: WorkflowProfile) -> WorkflowResult[PreparedWorkflow]:
    """Compile the exact source bytes under an explicitly selected profile."""
    return cast(
        "WorkflowResult[PreparedWorkflow]",
        json.loads(_rust._rust_core.compile_workflow_json(bytes(source), profile)),
    )


def parse_elapsed_duration(token: str) -> WorkflowResult[ElapsedDuration]:
    """Parse an exact elapsed-duration token into canonical nanoseconds (a decimal string)."""
    return cast(
        "WorkflowResult[ElapsedDuration]",
        json.loads(_rust._rust_core.parse_elapsed_duration_json(token)),
    )


def _decide(name: str, source: bytes, profile: str, request: object) -> str:
    function = getattr(_rust._rust_core, name, None)
    if function is None:
        raise ImportError("RUST_WORKFLOW_DECISIONS_MISSING")
    try:
        encoded = json.dumps(request, allow_nan=False)
    except (TypeError, ValueError) as error:
        findings = [
            {
                "code": "REQUEST",
                "path": "",
                "message": f"request cannot be encoded as JSON: {error}",
            }
        ]
        return json.dumps({"ok": False, "findings": findings})
    return cast("str", function(bytes(source), profile, encoded))


def admit_workflow(
    source: bytes, profile: WorkflowProfile, request: AdmitRequest
) -> WorkflowResult[AdmitResult]:
    """Decide admission for candidates from the complete history of this workflow."""
    return cast(
        "WorkflowResult[AdmitResult]",
        json.loads(_decide("admit_workflow_json", source, profile, request)),
    )


def initial_workflow_run_state(
    source: bytes,
    profile: WorkflowProfile,
    request: InitialRunStateRequest | None = None,
) -> WorkflowResult[InitialRunState]:
    """The run-state values a newly admitted enrollment starts with."""
    return cast(
        "WorkflowResult[InitialRunState]",
        json.loads(
            _decide(
                "initial_workflow_run_state_json",
                source,
                profile,
                {} if request is None else request,
            )
        ),
    )


def snapshot_workflow_run_state(
    source: bytes, profile: WorkflowProfile, request: RunStateRequest
) -> WorkflowResult[RunStateSnapshot]:
    """Validate and merge the record and the run state into one snapshot."""
    return cast(
        "WorkflowResult[RunStateSnapshot]",
        json.loads(
            _decide("snapshot_workflow_run_state_json", source, profile, request)
        ),
    )


def match_workflow_guard(
    source: bytes, profile: WorkflowProfile, request: GuardRequest
) -> WorkflowResult[GuardResult]:
    """The first due guard that matches the snapshot, or ``None``."""
    return cast(
        "WorkflowResult[GuardResult]",
        json.loads(_decide("match_workflow_guard_json", source, profile, request)),
    )


def select_workflow_branch(
    source: bytes, profile: WorkflowProfile, request: StepRequest
) -> WorkflowResult[BranchResult]:
    """The successor of a branch step after its due guards."""
    return cast(
        "WorkflowResult[BranchResult]",
        json.loads(
            _decide("select_workflow_branch_json", source, profile, request)
        ),
    )


def prepare_workflow_set(
    source: bytes, profile: WorkflowProfile, request: StepRequest
) -> WorkflowResult[SetResult]:
    """The checked run-state update and successor of a set step."""
    return cast(
        "WorkflowResult[SetResult]",
        json.loads(_decide("prepare_workflow_set_json", source, profile, request)),
    )


def prepare_workflow_effect(
    source: bytes, profile: WorkflowProfile, request: EffectRequest
) -> WorkflowResult[EffectIntent]:
    """Effect intent for a step (identity, body, route) or the guard exit that suppresses it."""
    return cast(
        "WorkflowResult[EffectIntent]",
        json.loads(
            _decide("prepare_workflow_effect_json", source, profile, request)
        ),
    )


def compare_workflow_effect(
    source: bytes, profile: WorkflowProfile, request: CompareEffectRequest
) -> WorkflowResult[EffectComparison]:
    """Compare a proposed effect with the durable original; optionally ask if a retry is admitted."""
    return cast(
        "WorkflowResult[EffectComparison]",
        json.loads(
            _decide("compare_workflow_effect_json", source, profile, request)
        ),
    )


def observe_workflow_effect(
    source: bytes, profile: WorkflowProfile, request: ObserveEffectRequest
) -> WorkflowResult[ObservedEffect]:
    """Replay an effect's admitted observation log; one resolution per observation."""
    return cast(
        "WorkflowResult[ObservedEffect]",
        json.loads(
            _decide("observe_workflow_effect_json", source, profile, request)
        ),
    )


def register_workflow_wait(
    source: bytes, profile: WorkflowProfile, request: RegisterWaitRequest
) -> WorkflowResult[RegisteredWait]:
    """Register a wait: guards are decided once and the durable registration is returned."""
    return cast(
        "WorkflowResult[RegisteredWait]",
        json.loads(_decide("register_workflow_wait_json", source, profile, request)),
    )


def resolve_workflow_wait(
    source: bytes, profile: WorkflowProfile, request: ResolveWaitRequest
) -> WorkflowResult[ResolvedWait]:
    """Replay a registered wait's resolution calls; one decision per call."""
    return cast(
        "WorkflowResult[ResolvedWait]",
        json.loads(
            _decide("resolve_workflow_wait_json", source, profile, request)
        ),
    )


def check_workflow_effect_outcome(
    source: bytes, profile: WorkflowProfile, request: EffectOutcomeRequest
) -> WorkflowResult[EffectOutcomeRoute]:
    """Type-check the reported outcome of an effect (also an unawaited one) and name its route."""
    return cast(
        "WorkflowResult[EffectOutcomeRoute]",
        json.loads(
            _decide("check_workflow_effect_outcome_json", source, profile, request)
        ),
    )


def prepare_workflow_intervention(
    source: bytes, profile: WorkflowProfile, request: InterventionRequest
) -> WorkflowResult[Intervention]:
    """Prepare an idempotent operator cancel or queued-only repin; returns the record to store."""
    return cast(
        "WorkflowResult[Intervention]",
        json.loads(
            _decide("prepare_workflow_intervention_json", source, profile, request)
        ),
    )


def compare_workflow_intervention(
    source: bytes, profile: WorkflowProfile, request: CompareInterventionRequest
) -> WorkflowResult[InterventionComparison]:
    """Classify a proposed intervention against the stored one: replay, conflict or different."""
    return cast(
        "WorkflowResult[InterventionComparison]",
        json.loads(
            _decide("compare_workflow_intervention_json", source, profile, request)
        ),
    )


def prepare_workflow_suppression(
    source: bytes, profile: WorkflowProfile, request: SuppressionRequest
) -> WorkflowResult[SuppressionResult]:
    """The declared suppression write for a typed event, or ``None``."""
    return cast(
        "WorkflowResult[SuppressionResult]",
        json.loads(
            _decide("prepare_workflow_suppression_json", source, profile, request)
        ),
    )


def assess_workflow_evidence(
    source: bytes, profile: WorkflowProfile, request: WorkflowEvidence
) -> WorkflowResult[EvidenceAssessment]:
    """Whether the recorded evidence still covers the compiled definition."""
    return cast(
        "WorkflowResult[EvidenceAssessment]",
        json.loads(
            _decide("assess_workflow_evidence_json", source, profile, request)
        ),
    )


class WorkflowEngine:
    """Namespace mirroring the TypeScript ``createWorkflowEngine`` object."""

    inspect_workflow = staticmethod(inspect_workflow)
    compile_workflow = staticmethod(compile_workflow)
    parse_elapsed_duration = staticmethod(parse_elapsed_duration)
    admit_workflow = staticmethod(admit_workflow)
    initial_workflow_run_state = staticmethod(initial_workflow_run_state)
    snapshot_workflow_run_state = staticmethod(snapshot_workflow_run_state)
    match_workflow_guard = staticmethod(match_workflow_guard)
    select_workflow_branch = staticmethod(select_workflow_branch)
    prepare_workflow_set = staticmethod(prepare_workflow_set)
    prepare_workflow_effect = staticmethod(prepare_workflow_effect)
    compare_workflow_effect = staticmethod(compare_workflow_effect)
    observe_workflow_effect = staticmethod(observe_workflow_effect)
    register_workflow_wait = staticmethod(register_workflow_wait)
    resolve_workflow_wait = staticmethod(resolve_workflow_wait)
    prepare_workflow_suppression = staticmethod(prepare_workflow_suppression)
    assess_workflow_evidence = staticmethod(assess_workflow_evidence)
    check_workflow_effect_outcome = staticmethod(check_workflow_effect_outcome)
    prepare_workflow_intervention = staticmethod(prepare_workflow_intervention)
    compare_workflow_intervention = staticmethod(compare_workflow_intervention)


def create_workflow_engine() -> WorkflowEngine:
    """Return the engine after proving the installed Rust extension carries the workflow profile."""
    # Extensions built before the decision functions still serve inspect and compile;
    # the decision functions then raise ImportError when called.
    if not hasattr(_rust._rust_core, "compile_workflow_json"):
        raise ImportError("RUST_WORKFLOW_PROFILE_MISSING")
    return WorkflowEngine()


__all__ = [
    "CORRELATED_PROFILE",
    "ELAPSED_DURATION_PROFILE",
    "PROFILE",
    "AdmissionCandidate",
    "AdmissionHistory",
    "AdmitRequest",
    "AdmitResult",
    "AdmittedAdmission",
    "BooleanScalar",
    "BranchResult",
    "CompareEffectRequest",
    "CompareInterventionRequest",
    "CountDurationValue",
    "DeadlineWait",
    "DurableIntent",
    "DurationScalar",
    "EffectComparison",
    "EffectOutcomeRequest",
    "EffectOutcomeRoute",
    "EffectIntent",
    "EffectInvocation",
    "EffectObservation",
    "EffectRequest",
    "EffectResolution",
    "ElapsedDuration",
    "ElapsedDurationValue",
    "EventWait",
    "EvidenceAssessment",
    "EvidenceOutcome",
    "GuardMatch",
    "GuardRequest",
    "GuardResult",
    "InitialRunState",
    "InitialRunStateRequest",
    "InstantScalar",
    "IntegerScalar",
    "Intervention",
    "InterventionComparison",
    "InterventionRequest",
    "InterventionTarget",
    "ObserveEffectRequest",
    "ObservedEffect",
    "OutcomeObservation",
    "PendingEffect",
    "PendingWait",
    "PlainAdmission",
    "PreparedWorkflow",
    "RegisterWaitRequest",
    "RegisteredWait",
    "RegisteredWaitValue",
    "ReplaceAdmission",
    "ResolveWaitRequest",
    "ResolvedEffect",
    "ResolvedWait",
    "RetainedVersion",
    "RetryQuestion",
    "RunStateRequest",
    "RunStateSnapshot",
    "SetResult",
    "SetUpdate",
    "SignalObservation",
    "StepRequest",
    "SuppressedStep",
    "SuppressionRequest",
    "SuppressionResult",
    "SuppressionWrite",
    "TextScalar",
    "WaitCall",
    "WaitDeadline",
    "WaitDecision",
    "WaitEvent",
    "WaitRegistration",
    "WorkflowAdmission",
    "WorkflowEngine",
    "WorkflowEnrollment",
    "WorkflowEvidence",
    "WorkflowFinding",
    "WorkflowInspection",
    "WorkflowProfile",
    "WorkflowRecord",
    "WorkflowResult",
    "WorkflowScalar",
    "WorkflowStep",
    "admit_workflow",
    "assess_workflow_evidence",
    "check_workflow_effect_outcome",
    "compare_workflow_effect",
    "compare_workflow_intervention",
    "compile_workflow",
    "create_workflow_engine",
    "initial_workflow_run_state",
    "inspect_workflow",
    "match_workflow_guard",
    "observe_workflow_effect",
    "parse_elapsed_duration",
    "prepare_workflow_effect",
    "prepare_workflow_intervention",
    "prepare_workflow_set",
    "prepare_workflow_suppression",
    "register_workflow_wait",
    "resolve_workflow_wait",
    "select_workflow_branch",
    "snapshot_workflow_run_state",
]
