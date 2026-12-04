// SPDX-License-Identifier: MIT OR Apache-2.0
//! JSON-in/JSON-out wrappers over the pure workflow decision functions.
//!
//! Every function takes the exact source bytes, the compile profile and one request
//! document, recompiles, calls the Rust decision function and encodes its result in
//! the shared `{ok, value | findings}` envelope. Nothing here reads a clock or
//! performs I/O; the consumer supplies every instant, ordinal, snapshot and
//! observation. Stateful Rust values (the effect await window and the wait
//! registration) are rebuilt on each call and driven through the supplied
//! observation log, so no state survives between calls.

use serde_json::{json, Map, Value};
use umf_core::{
    exact_duration::{DurationUnit, ExactDuration},
    rfc3339_exact_instant::{parse_rfc3339_exact_instant, Rfc3339ExactInstant},
    workflow::{
        self, Admission, Candidate, CompiledWorkflow, EffectDecision, EffectInvocation,
        EffectObservation, EffectResolution, Enrollment, Event, Evidence, EvidenceKind,
        EvidenceOutcome, EvidenceStatus, Finding, History, Record, RegisterWait, Replay, Scalar,
        SetDecision, WaitDecision, WorkflowError, EVIDENCE_PROFILE,
    },
    Context,
};

use super::result_json;

type Outcome<T> = Result<T, WorkflowError>;

/// Largest integer a JSON number carries exactly in every host.
const SAFE_INTEGER: u64 = 9_007_199_254_740_991;

fn fail<T>(code: &'static str, path: &str, message: impl Into<String>) -> Outcome<T> {
    Err(WorkflowError(vec![Finding {
        code,
        path: path.to_owned(),
        message: message.into(),
    }]))
}

/// A request member together with its JSON Pointer, for precise findings.
#[derive(Clone, Copy)]
struct At<'a> {
    value: &'a Value,
    path: &'a str,
}

struct Member {
    value: Value,
    path: String,
}

impl Member {
    fn at(&self) -> At<'_> {
        At {
            value: &self.value,
            path: &self.path,
        }
    }
}

impl<'a> At<'a> {
    fn child(self, key: &str) -> Outcome<Member> {
        let path = format!(
            "{}/{}",
            self.path,
            key.replace('~', "~0").replace('/', "~1")
        );
        match self.value.get(key) {
            Some(value) => Ok(Member {
                value: value.clone(),
                path,
            }),
            None => fail("REQUEST", &path, "required member is missing"),
        }
    }

    fn optional(self, key: &str) -> Option<Member> {
        self.value
            .get(key)
            .filter(|value| !value.is_null())
            .map(|value| Member {
                value: value.clone(),
                path: format!("{}/{key}", self.path),
            })
    }

    fn text(self) -> Outcome<&'a str> {
        match self.value.as_str() {
            Some(text) => Ok(text),
            None => fail("REQUEST", self.path, "expected a string"),
        }
    }

    fn flag(self) -> Outcome<bool> {
        match self.value.as_bool() {
            Some(flag) => Ok(flag),
            None => fail("REQUEST", self.path, "expected a boolean"),
        }
    }

    fn count(self, limit: u64) -> Outcome<u64> {
        match self.value.as_u64() {
            Some(count) if count <= limit => Ok(count),
            _ => fail(
                "REQUEST",
                self.path,
                format!("expected a nonnegative integer no greater than {limit}"),
            ),
        }
    }

    fn items(self) -> Outcome<Vec<Member>> {
        match self.value.as_array() {
            Some(items) => Ok(items
                .iter()
                .enumerate()
                .map(|(index, value)| Member {
                    value: value.clone(),
                    path: format!("{}/{index}", self.path),
                })
                .collect()),
            None => fail("REQUEST", self.path, "expected an array"),
        }
    }

    fn object(self) -> Outcome<&'a Map<String, Value>> {
        match self.value.as_object() {
            Some(object) => Ok(object),
            None => fail("REQUEST", self.path, "expected an object"),
        }
    }
}

fn instant(at: At<'_>) -> Outcome<Rfc3339ExactInstant> {
    parse_rfc3339_exact_instant(&umf_core::Value::string_utf8(at.text()?))
        .or_else(|error| fail("INSTANT", at.path, error.to_string()))
}

fn instant_json(value: &Rfc3339ExactInstant) -> Value {
    json!(value
        .original_text()
        .to_utf8()
        .expect("parsed instants are UTF-8"))
}

fn duration(at: At<'_>) -> Outcome<ExactDuration> {
    let kind = at.child("kind")?;
    let parsed = match kind.at().text()? {
        "elapsed" => ExactDuration::parse(at.child("text")?.at().text()?),
        "count" => {
            let unit = at.child("unit")?;
            let unit = match unit.at().text()? {
                "ns" => DurationUnit::Nanosecond,
                "us" => DurationUnit::Microsecond,
                "ms" => DurationUnit::Millisecond,
                "s" => DurationUnit::Second,
                "min" => DurationUnit::Minute,
                "h" => DurationUnit::Hour,
                "fixed-day" => DurationUnit::FixedDay,
                "fixed-week" => DurationUnit::FixedWeek,
                _ => return fail("REQUEST", &unit.path, "unsupported duration unit"),
            };
            ExactDuration::from_count(at.child("count")?.at().text()?, unit)
        }
        _ => return fail("REQUEST", &kind.path, "expected elapsed or count"),
    };
    parsed.or_else(|error| fail("DURATION", at.path, error.to_string()))
}

/// Scalars travel as `{"type": domain, "value": ...}`. Integers are canonical
/// decimal strings, durations use the workflow's duration object and instants are
/// RFC 3339 text.
fn scalar(at: At<'_>) -> Outcome<Scalar> {
    let domain = at.child("type")?;
    let value = at.child("value")?;
    Ok(match domain.at().text()? {
        "boolean" => Scalar::Boolean(value.at().flag()?),
        "text" => Scalar::Text(value.at().text()?.to_owned()),
        "integer" => {
            let token = value.at().text()?;
            match token
                .parse::<i128>()
                .ok()
                .filter(|integer| integer.to_string() == token)
            {
                Some(integer) => Scalar::Integer(integer),
                None => {
                    return fail(
                        "INTEGER",
                        &value.path,
                        "expected a canonical signed 128-bit integer string",
                    )
                }
            }
        }
        "duration" => Scalar::Duration(duration(value.at())?),
        "instant" => Scalar::Instant(instant(value.at())?),
        _ => return fail("REQUEST", &domain.path, "unsupported scalar type"),
    })
}

fn scalar_json(value: &Scalar) -> Value {
    match value {
        Scalar::Boolean(value) => json!({"type": "boolean", "value": value}),
        Scalar::Text(value) => json!({"type": "text", "value": value}),
        Scalar::Integer(value) => json!({"type": "integer", "value": value.to_string()}),
        Scalar::Duration(value) => json!({"type": "duration", "value": {
            "kind": "count", "count": value.canonical_nanoseconds(), "unit": "ns",
        }}),
        Scalar::Instant(value) => json!({"type": "instant", "value": instant_json(value)}),
    }
}

fn record(at: At<'_>) -> Outcome<Record> {
    at.object()?
        .iter()
        .map(|(key, value)| {
            let path = format!("{}/{}", at.path, key.replace('~', "~0").replace('/', "~1"));
            Ok((key.clone(), scalar(At { value, path: &path })?))
        })
        .collect()
}

fn optional_record(at: At<'_>, key: &str) -> Outcome<Record> {
    at.optional(key)
        .map_or_else(|| Ok(Record::new()), |member| record(member.at()))
}

fn record_json<'a>(record: impl IntoIterator<Item = (&'a String, &'a Scalar)>) -> Value {
    Value::Object(
        record
            .into_iter()
            .map(|(key, value)| (key.clone(), scalar_json(value)))
            .collect(),
    )
}

fn enrollment(at: At<'_>) -> Outcome<Enrollment> {
    Ok(Enrollment {
        workflow: at.child("workflow")?.at().text()?.to_owned(),
        version: at.child("version")?.at().text()?.to_owned(),
        definition_digest: at.child("definitionDigest")?.at().text()?.to_owned(),
        record: at.child("record")?.at().text()?.to_owned(),
        id: at.child("id")?.at().text()?.to_owned(),
    })
}

fn enrollment_json(value: &Enrollment) -> Value {
    json!({
        "workflow": value.workflow,
        "version": value.version,
        "definitionDigest": value.definition_digest,
        "record": value.record,
        "id": value.id,
    })
}

fn prefixed(prefix: &str, error: WorkflowError) -> WorkflowError {
    WorkflowError(
        error
            .0
            .into_iter()
            .map(|finding| Finding {
                path: format!("{prefix}{}", finding.path),
                ..finding
            })
            .collect(),
    )
}

/// Compile the pinned source, decode the request and run one decision.
fn run(
    source: &[u8],
    profile: &str,
    request: &str,
    decide: impl FnOnce(&CompiledWorkflow, At<'_>) -> Outcome<Value>,
) -> String {
    let result = (|| {
        let workflow = workflow::compile(source, profile, &mut Context::ordinary())?;
        let request: Value = match serde_json::from_str(request) {
            Ok(value) => value,
            Err(error) => return fail("REQUEST", "", format!("request is not JSON: {error}")),
        };
        decide(
            &workflow,
            At {
                value: &request,
                path: "",
            },
        )
    })();
    result_json(result)
}

fn step_view(request: At<'_>) -> Outcome<(String, bool)> {
    Ok((
        request.child("step")?.at().text()?.to_owned(),
        request.child("entering")?.at().flag()?,
    ))
}

/// Decide admission for candidates against the workflow's complete history.
///
/// Request: `{candidates: [{record, enrollmentId}], history: [{enrollment,
/// terminalAt: string | null}], now}`.
pub fn admit(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        let candidates = request.child("candidates")?;
        let candidates = candidates
            .at()
            .items()?
            .iter()
            .map(|row| {
                Ok((
                    row.at().child("record")?.at().text()?.to_owned(),
                    row.at().child("enrollmentId")?.at().text()?.to_owned(),
                ))
            })
            .collect::<Outcome<Vec<_>>>()?;
        let history = request.child("history")?;
        let history = history
            .at()
            .items()?
            .iter()
            .map(|row| {
                let pin = enrollment(row.at().child("enrollment")?.at())?;
                let terminal = row
                    .at()
                    .optional("terminalAt")
                    .map(|member| instant(member.at()))
                    .transpose()?;
                Ok((pin, terminal))
            })
            .collect::<Outcome<Vec<_>>>()?;
        let now = instant(request.child("now")?.at())?;
        let borrowed: Vec<Candidate<'_>> = candidates
            .iter()
            .map(|(record, enrollment_id)| Candidate {
                record,
                enrollment_id,
            })
            .collect();
        let rows: Vec<History<'_>> = history
            .iter()
            .map(|(enrollment, terminal_at)| History {
                enrollment,
                terminal_at: terminal_at.as_ref(),
            })
            .collect();
        let admissions = workflow
            .admit_batch(&borrowed, &rows, &now)?
            .into_iter()
            .map(|admission| match admission {
                Admission::Admitted(next) => {
                    json!({"kind": "admitted", "enrollment": enrollment_json(&next)})
                }
                Admission::Replace { previous, next } => json!({
                    "kind": "replace",
                    "previous": enrollment_json(&previous),
                    "next": enrollment_json(&next),
                }),
                Admission::DuplicateRecord => json!({"kind": "duplicateRecord"}),
                Admission::DuplicateEnrollment => json!({"kind": "duplicateEnrollment"}),
                Admission::Active => json!({"kind": "active"}),
                Admission::ReentryDenied => json!({"kind": "reentryDenied"}),
            })
            .collect::<Vec<_>>();
        let retained = workflow
            .retained_versions(&rows)
            .into_iter()
            .map(|(version, digest)| json!({"version": version, "definitionDigest": digest}))
            .collect::<Vec<_>>();
        Ok(json!({"admissions": admissions, "retainedVersions": retained}))
    })
}

/// The run-state values a newly admitted enrollment starts with. Request: `{}`.
pub fn initial_run_state(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, _| {
        Ok(json!({"runState": record_json(&workflow.initial_run_state())}))
    })
}

/// Validate and merge the host's record and run state. Request: `{record, runState}`.
pub fn snapshot_with_run_state(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        let record = record(request.child("record")?.at())?;
        let state = optional_record(request, "runState")?;
        let snapshot = workflow.snapshot_with_run_state(&record, &state)?;
        Ok(json!({"snapshot": record_json(&snapshot)}))
    })
}

/// First due guard that matches. Request: `{step, entering, snapshot, fresh?}`;
/// `fresh` carries the effect facts and is only read at effect steps.
pub fn matching_guard(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        let (step, entering) = step_view(request)?;
        let snapshot = record(request.child("snapshot")?.at())?;
        let fresh = optional_record(request, "fresh")?;
        let matched = workflow.matching_guard(&step, entering, &snapshot, &fresh)?;
        Ok(json!({"match": matched.map(|guard| json!({"index": guard.index, "exit": guard.exit}))}))
    })
}

/// Successor of a branch step. Request: `{step, entering, snapshot}`.
pub fn branch_destination(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        let (step, entering) = step_view(request)?;
        let snapshot = record(request.child("snapshot")?.at())?;
        let next = workflow.branch_destination(&step, entering, &snapshot)?;
        Ok(json!({"next": next}))
    })
}

/// Update and successor for a set step. Request: `{step, entering, snapshot}`.
pub fn prepare_set(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        let (step, entering) = step_view(request)?;
        let snapshot = record(request.child("snapshot")?.at())?;
        Ok(match workflow.prepare_set(&step, entering, &snapshot)? {
            SetDecision::Suppressed { exit } => json!({"kind": "suppressed", "exit": exit}),
            SetDecision::Update {
                target,
                value,
                next,
            } => json!({
                "kind": "update",
                "target": target,
                "value": scalar_json(&value),
                "next": next,
            }),
        })
    })
}

struct EffectRequest {
    step: String,
    entering: bool,
    record: Record,
    fresh: Record,
    enrollment: Enrollment,
}

fn effect_request(at: At<'_>) -> Outcome<EffectRequest> {
    let (step, entering) = step_view(at)?;
    Ok(EffectRequest {
        step,
        entering,
        record: record(at.child("record")?.at())?,
        fresh: optional_record(at, "fresh")?,
        enrollment: enrollment(at.child("enrollment")?.at())?,
    })
}

fn invocation<'w>(
    workflow: &'w CompiledWorkflow,
    request: &EffectRequest,
) -> Outcome<Result<EffectInvocation<'w>, &'w str>> {
    Ok(
        match workflow.prepare_effect(
            &request.step,
            request.entering,
            &request.record,
            &request.fresh,
            &request.enrollment,
        )? {
            EffectDecision::Suppressed(exit) => Err(exit),
            EffectDecision::Invocation(invocation) => Ok(invocation),
        },
    )
}

fn live<'w>(
    workflow: &'w CompiledWorkflow,
    request: &EffectRequest,
    path: &str,
) -> Outcome<EffectInvocation<'w>> {
    invocation(workflow, request)?.or_else(|exit| {
        fail(
            "SUPPRESSED",
            path,
            format!("guards route this step to {exit}; there is no effect to track"),
        )
    })
}

/// Effect intent for a step, or the guard exit that suppresses it. Request:
/// `{step, entering, record, fresh, enrollment}`.
pub fn prepare_effect(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        let effect = effect_request(request)?;
        Ok(match invocation(workflow, &effect)? {
            Err(exit) => json!({"kind": "suppressed", "exit": exit}),
            Ok(intent) => json!({
                "kind": "invocation",
                "effect": intent.effect(),
                "action": intent.action(),
                "actionRevision": intent.action_revision(),
                "awaitMode": intent.await_mode(),
                "idempotencyEnforcement": intent.idempotency_enforcement(),
                "identity": intent.identity().encoded(),
                "body": intent.body().iter().map(|(name, value)| (name.clone(), scalar_json(value))).collect::<Map<_, _>>(),
                "bodyDigest": intent.body_digest(),
                "dispatchDestination": intent.dispatch_destination(),
            }),
        })
    })
}

/// Compare a proposed effect with the durable original and optionally ask whether
/// a retry is admitted. Request: `{current: <effect request>, original: <effect
/// request>, retry?: {outcome, retriesSoFar, reconciled, wasAccepted}}`.
pub fn compare_effect(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        let current = effect_request(request.child("current")?.at())?;
        let original = effect_request(request.child("original")?.at())?;
        let current = live(workflow, &current, "/current")?;
        let original = live(workflow, &original, "/original")?;
        let replay = match current.against(&original) {
            Replay::DifferentIdentity => "differentIdentity",
            Replay::SameBody => "sameBody",
            Replay::ConflictingBody => "conflictingBody",
        };
        let permits = match request.optional("retry") {
            None => Value::Null,
            Some(retry) => {
                let retry = retry.at();
                let outcome = retry.child("outcome")?;
                let retries = retry.child("retriesSoFar")?;
                let reconciled = retry.child("reconciled")?;
                let accepted = retry.child("wasAccepted")?;
                json!(current
                    .permits_retry(
                        &original,
                        outcome.at().text()?,
                        u16::try_from(retries.at().count(u64::from(u16::MAX))?)
                            .expect("bounded by u16::MAX"),
                        reconciled.at().flag()?,
                        accepted.at().flag()?,
                    )
                    .map_err(|error| prefixed("/retry", error))?)
            }
        };
        Ok(json!({"replay": replay, "permitsRetry": permits}))
    })
}

/// Replay an effect's observation log through its await window. Request:
/// `{effect: <effect request>, at, observations: [{at, kind: "acceptance" |
/// "outcome" | "watermark", id?, output?}]}`. `at` is the durable intent time.
/// The result carries one resolution per observation, in order. Supply only
/// observations the consumer has admitted; a refused observation fails the call
/// and its finding paths name the offending index.
pub fn observe_effect(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        let effect = effect_request(request.child("effect")?.at())?;
        let intent = live(workflow, &effect, "/effect")?;
        let begun = instant(request.child("at")?.at())?;
        let log = request.child("observations")?;
        let mut observations = Vec::new();
        for row in log.at().items()? {
            let at = instant(row.at().child("at")?.at())?;
            let kind = row.at().child("kind")?;
            let observed = match kind.at().text()? {
                "acceptance" => (None, None),
                "watermark" => (None, None),
                "outcome" => (
                    Some(row.at().child("id")?.at().text()?.to_owned()),
                    Some(scalar(row.at().child("output")?.at())?),
                ),
                _ => return fail("REQUEST", &kind.path, "unsupported observation kind"),
            };
            observations.push((at, kind.at().text()?.to_owned(), observed));
        }
        let mut window = intent.begin_await(&begun)?;
        let mut resolutions = Vec::new();
        for (index, (at, kind, (id, output))) in observations.iter().enumerate() {
            let observation = match (kind.as_str(), id, output) {
                ("outcome", Some(id), Some(output)) => EffectObservation::Outcome { id, output },
                ("acceptance", ..) => EffectObservation::Acceptance,
                _ => EffectObservation::Watermark,
            };
            let resolution = window
                .observe(at, observation)
                .map_err(|error| prefixed(&format!("/observations/{index}"), error))?;
            resolutions.push(match resolution {
                EffectResolution::Pending => json!({"status": "pending"}),
                EffectResolution::Late => json!({"status": "late"}),
                EffectResolution::Resolved {
                    outcome,
                    next,
                    was_accepted,
                } => json!({
                    "status": "resolved",
                    "outcome": outcome,
                    "next": next,
                    "wasAccepted": was_accepted,
                }),
            });
        }
        Ok(json!({"resolutions": resolutions}))
    })
}

fn event_request(
    at: At<'_>,
) -> Outcome<(
    String,
    String,
    Scalar,
    Option<Enrollment>,
    Rfc3339ExactInstant,
    u64,
)> {
    Ok((
        at.child("kind")?.at().text()?.to_owned(),
        at.child("id")?.at().text()?.to_owned(),
        scalar(at.child("key")?.at())?,
        at.optional("enrollment")
            .map(|member| enrollment(member.at()))
            .transpose()?,
        instant(at.child("at")?.at())?,
        at.child("ordinal")?.at().count(SAFE_INTEGER)?,
    ))
}

/// Register a wait and replay its resolution calls. Request: `{step, entering,
/// record, enrollment, ordinal, previous, registered, calls: [{watermark,
/// events: [{kind, id, key, enrollment | null, at, ordinal}]}]}`. `previous` is the
/// prior step's completion and anchors relative waits. Each call receives the
/// complete event set up to its watermark; a call after the wait has resolved is
/// refused exactly as in Rust. The result carries the deadline, one decision per
/// call and the conflicting event IDs recorded so far.
pub fn resolve_wait(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        let (step, entering) = step_view(request)?;
        let record = record(request.child("record")?.at())?;
        let pin = enrollment(request.child("enrollment")?.at())?;
        let ordinal = request.child("ordinal")?.at().count(SAFE_INTEGER)?;
        let previous = instant(request.child("previous")?.at())?;
        let registered = instant(request.child("registered")?.at())?;
        let mut calls = Vec::new();
        for call in request.child("calls")?.at().items()? {
            let watermark = instant(call.at().child("watermark")?.at())?;
            let events = call
                .at()
                .child("events")?
                .at()
                .items()?
                .iter()
                .map(|row| event_request(row.at()))
                .collect::<Outcome<Vec<_>>>()?;
            calls.push((watermark, events));
        }
        let mut wait = match workflow.register_wait(
            &step,
            entering,
            &record,
            &pin,
            ordinal,
            &previous,
            &registered,
        )? {
            RegisterWait::Suppressed(exit) => {
                return Ok(json!({"kind": "suppressed", "exit": exit}))
            }
            RegisterWait::Registered(wait) => wait,
        };
        let deadline = json!({
            "utcSeconds": wait.deadline().utc_seconds().to_string(),
            "fractionalDigits": wait.deadline().fractional_digits(),
        });
        let mut decisions = Vec::new();
        for (index, (watermark, events)) in calls.iter().enumerate() {
            let events: Vec<Event<'_>> = events
                .iter()
                .map(|(kind, id, key, pin, at, ordinal)| Event {
                    kind,
                    id,
                    key,
                    enrollment: pin.as_ref(),
                    at,
                    ordinal: *ordinal,
                })
                .collect();
            decisions.push(
                match wait
                    .resolve(watermark, &events)
                    .map_err(|error| prefixed(&format!("/calls/{index}"), error))?
                {
                    WaitDecision::Pending => json!({"status": "pending"}),
                    WaitDecision::Event { id, next } => {
                        json!({"status": "event", "id": id, "next": next})
                    }
                    WaitDecision::Deadline(next) => json!({"status": "deadline", "next": next}),
                },
            );
        }
        Ok(json!({
            "kind": "registered",
            "deadline": deadline,
            "decisions": decisions,
            "conflictingEventIds": wait.conflicting_event_ids().iter().collect::<Vec<_>>(),
        }))
    })
}

/// The declared suppression write for a typed event, or null. Request:
/// `{event, key}`.
pub fn suppression_write(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        let event = request.child("event")?;
        let key = scalar(request.child("key")?.at())?;
        let write = workflow.suppression_write(event.at().text()?, &key)?;
        Ok(json!({"write": write.map(|write| json!({
            "store": write.store,
            "scope": write.scope,
            "fact": write.fact,
            "reason": write.reason,
            "key": scalar_json(write.key),
            "maxStaleness": scalar_json(&Scalar::Duration(write.max_staleness)),
        }))}))
    })
}

fn evidence(at: At<'_>) -> Outcome<Evidence> {
    let profile = at.child("profile")?;
    if profile.at().text()? != EVIDENCE_PROFILE {
        return fail("EVIDENCE", &profile.path, "unsupported evidence profile");
    }
    let kind = at.child("kind")?;
    let kind = match kind.at().text()? {
        "static-check" => EvidenceKind::StaticCheck,
        "bounded-model-check" => EvidenceKind::BoundedModelCheck,
        "differential-test" => EvidenceKind::Differential,
        "mutation-control" => EvidenceKind::MutationControl,
        "runtime-run" => EvidenceKind::RuntimeRun,
        _ => return fail("EVIDENCE", &kind.path, "unsupported evidence kind"),
    };
    let outcome = at.child("outcome")?;
    let status = outcome.at().child("status")?;
    let outcome = match status.at().text()? {
        "passed" => EvidenceOutcome::Passed,
        "failed" => EvidenceOutcome::Failed {
            counterexample: outcome
                .at()
                .child("counterexample")?
                .at()
                .text()?
                .to_owned(),
        },
        "inconclusive" => EvidenceOutcome::Inconclusive {
            reason: outcome.at().child("reason")?.at().text()?.to_owned(),
        },
        _ => return fail("EVIDENCE", &status.path, "unsupported evidence status"),
    };
    let assumptions = at
        .child("assumptions")?
        .at()
        .items()?
        .iter()
        .map(|item| item.at().text().map(str::to_owned))
        .collect::<Outcome<Vec<_>>>()?;
    Ok(Evidence {
        property: at.child("property")?.at().text()?.to_owned(),
        kind,
        tool: at.child("tool")?.at().text()?.to_owned(),
        tool_version: at.child("toolVersion")?.at().text()?.to_owned(),
        definition_digest: at.child("definitionDigest")?.at().text()?.to_owned(),
        profile: at.child("definitionProfile")?.at().text()?.to_owned(),
        bounds: at.child("bounds")?.at().text()?.to_owned(),
        assumptions,
        outcome,
    })
}

/// Whether recorded evidence still covers the compiled definition. Request: the
/// evidence record in its serialized `umf.workflow.evidence/1` form.
pub fn assess_evidence(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        let record = evidence(request)?;
        let status = match record.assess(workflow)? {
            EvidenceStatus::Current(_) => "current",
            EvidenceStatus::Stale(_) => "stale",
        };
        let serialized = record.to_json()?;
        Ok(json!({"status": status, "outcome": serialized["outcome"]}))
    })
}
