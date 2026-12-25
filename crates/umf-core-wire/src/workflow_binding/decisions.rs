// SPDX-License-Identifier: MIT OR Apache-2.0

use std::panic::{catch_unwind, AssertUnwindSafe};

use serde_json::{json, Map, Value};
use umf_core::{
    exact_duration::{Deadline, ExactDuration},
    rfc3339_exact_instant::{parse_rfc3339_exact_instant, Rfc3339ExactInstant},
    workflow::{
        self, Admission, Candidate, CompiledWorkflow, DurableIntent, EffectDecision,
        EffectInvocation, EffectObservation, EffectResolution, Enrollment, Event, Evidence,
        EvidenceKind, EvidenceOutcome, EvidenceStatus, Finding, History, Intervention,
        InterventionKind, Record, RegisterWait, Replay, Scalar, SetDecision, WaitDecision,
        WorkflowError, EVIDENCE_PROFILE,
    },
    Context,
};

use super::result_json;

type Outcome<T> = Result<T, WorkflowError>;
type Rules<'a> = &'a [(&'a str, &'a str)];

const SAFE_INTEGER: u64 = 9_007_199_254_740_991;
pub const MAX_REQUEST_BYTES: usize = 8 * 1024 * 1024;

fn fail<T>(code: &'static str, path: &str, message: impl Into<String>) -> Outcome<T> {
    Err(WorkflowError(vec![Finding {
        code,
        path: path.to_owned(),
        message: message.into(),
    }]))
}

fn remap(error: WorkflowError, rules: Rules<'_>, prefix: &str) -> WorkflowError {
    WorkflowError(
        error
            .0
            .into_iter()
            .map(|finding| {
                let path = rules
                    .iter()
                    .find_map(|(from, to)| {
                        if finding.path == *from {
                            Some((*to).to_owned())
                        } else {
                            finding
                                .path
                                .strip_prefix(&format!("{from}/"))
                                .map(|rest| format!("{to}/{rest}"))
                        }
                    })
                    .unwrap_or(finding.path);
                Finding {
                    path: format!("{prefix}{path}"),
                    ..finding
                }
            })
            .collect(),
    )
}

fn core<T>(result: Result<T, WorkflowError>, rules: Rules<'_>, prefix: &str) -> Outcome<T> {
    result.map_err(|error| remap(error, rules, prefix))
}

#[derive(Clone)]
struct At<'a> {
    value: &'a Value,
    path: String,
}

impl<'a> At<'a> {
    fn child(&self, key: &str) -> Outcome<At<'a>> {
        match self.optional(key) {
            Some(member) => Ok(member),
            None => fail(
                "REQUEST",
                &self.member_path(key),
                "required member is missing",
            ),
        }
    }

    fn member_path(&self, key: &str) -> String {
        format!(
            "{}/{}",
            self.path,
            key.replace('~', "~0").replace('/', "~1")
        )
    }

    fn optional(&self, key: &str) -> Option<At<'a>> {
        self.value
            .get(key)
            .filter(|value| !value.is_null())
            .map(|value| At {
                value,
                path: self.member_path(key),
            })
    }

    fn only(&self, allowed: &[&str]) -> Outcome<&'a Map<String, Value>> {
        let object = self.object()?;
        match object.keys().find(|key| !allowed.contains(&key.as_str())) {
            Some(unknown) => fail(
                "REQUEST",
                &self.member_path(unknown),
                "member is outside this request shape",
            ),
            None => Ok(object),
        }
    }

    fn text(&self) -> Outcome<&'a str> {
        match self.value.as_str() {
            Some(text) => Ok(text),
            None => fail("REQUEST", &self.path, "expected a string"),
        }
    }

    fn flag(&self) -> Outcome<bool> {
        match self.value.as_bool() {
            Some(flag) => Ok(flag),
            None => fail("REQUEST", &self.path, "expected a boolean"),
        }
    }

    fn count(&self, limit: u64) -> Outcome<u64> {
        let whole = self.value.as_u64().or_else(|| {
            self.value
                .as_f64()
                .filter(|number| number.fract() == 0.0 && *number >= 0.0 && *number <= limit as f64)
                .map(|number| number as u64)
        });
        match whole {
            Some(count) if count <= limit => Ok(count),
            _ => fail(
                "REQUEST",
                &self.path,
                format!("expected a nonnegative integer no greater than {limit}"),
            ),
        }
    }

    fn items(&self) -> Outcome<Vec<At<'a>>> {
        match self.value.as_array() {
            Some(items) => Ok(items
                .iter()
                .enumerate()
                .map(|(index, value)| At {
                    value,
                    path: format!("{}/{index}", self.path),
                })
                .collect()),
            None => fail("REQUEST", &self.path, "expected an array"),
        }
    }

    fn object(&self) -> Outcome<&'a Map<String, Value>> {
        match self.value.as_object() {
            Some(object) => Ok(object),
            None => fail("REQUEST", &self.path, "expected an object"),
        }
    }
}

fn instant(at: &At<'_>) -> Outcome<Rfc3339ExactInstant> {
    parse_rfc3339_exact_instant(&umf_core::Value::string_utf8(at.text()?))
        .or_else(|error| fail("INSTANT", &at.path, error.to_string()))
}

fn instant_json(value: &Rfc3339ExactInstant) -> Value {
    json!(value
        .original_text()
        .to_utf8()
        .expect("parsed instants are UTF-8"))
}

fn deadline_json(deadline: &Deadline) -> Value {
    json!({
        "utcSeconds": deadline.utc_seconds().to_string(),
        "fractionalDigits": deadline.fractional_digits(),
    })
}

fn duration(at: &At<'_>) -> Outcome<ExactDuration> {
    let kind = at.child("kind")?;
    match kind.text()? {
        "elapsed" => {
            at.only(&["kind", "text"])?;
            at.child("text")?.text()?;
        }
        "count" => {
            at.only(&["kind", "count", "unit"])?;
            at.child("count")?.text()?;
            let unit = at.child("unit")?;
            if !["ns", "us", "ms", "s", "min", "h", "fixed-day", "fixed-week"]
                .contains(&unit.text()?)
            {
                return fail("REQUEST", &unit.path, "unsupported duration unit");
            }
        }
        _ => return fail("REQUEST", &kind.path, "expected elapsed or count"),
    }
    workflow::duration(at.value, &at.path)
}

fn scalar(at: &At<'_>) -> Outcome<Scalar> {
    at.only(&["type", "value"])?;
    let domain = at.child("type")?;
    let value = at.child("value")?;
    Ok(match domain.text()? {
        "boolean" => Scalar::Boolean(value.flag()?),
        "text" => Scalar::Text(value.text()?.to_owned()),
        "integer" => {
            let token = value.text()?;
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
        "duration" => Scalar::Duration(duration(&value)?),
        "instant" => Scalar::Instant(instant(&value)?),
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

fn record(at: &At<'_>) -> Outcome<Record> {
    at.object()?
        .keys()
        .map(|key| Ok((key.clone(), scalar(&at.child(key)?)?)))
        .collect()
}

fn optional_record(at: &At<'_>, key: &str) -> Outcome<Record> {
    at.optional(key)
        .map_or_else(|| Ok(Record::new()), |member| record(&member))
}

fn record_json<'a>(record: impl IntoIterator<Item = (&'a String, &'a Scalar)>) -> Value {
    Value::Object(
        record
            .into_iter()
            .map(|(key, value)| (key.clone(), scalar_json(value)))
            .collect(),
    )
}

fn enrollment(at: &At<'_>) -> Outcome<Enrollment> {
    if let Some(legacy) = at.optional("definitionDigest") {
        return fail(
            "REQUEST",
            &legacy.path,
            "a pin carries sourceDigest; definitionDigest names the lowered digest in compile results and evidence",
        );
    }
    at.only(&["workflow", "version", "sourceDigest", "record", "id"])?;
    let digest = at.child("sourceDigest")?;
    Ok(Enrollment {
        workflow: at.child("workflow")?.text()?.to_owned(),
        version: at.child("version")?.text()?.to_owned(),
        source_digest: digest.text()?.to_owned(),
        record: at.child("record")?.text()?.to_owned(),
        id: at.child("id")?.text()?.to_owned(),
    })
}

fn enrollment_json(value: &Enrollment) -> Value {
    json!({
        "workflow": value.workflow,
        "version": value.version,
        "sourceDigest": value.source_digest,
        "record": value.record,
        "id": value.id,
    })
}

fn run(
    source: &[u8],
    profile: &str,
    request: &str,
    decide: impl FnOnce(&CompiledWorkflow, &At<'_>) -> Outcome<Value>,
) -> String {
    let attempt = catch_unwind(AssertUnwindSafe(|| {
        if request.len() > MAX_REQUEST_BYTES {
            return fail(
                "LIMIT",
                "",
                format!("request exceeds {MAX_REQUEST_BYTES} bytes"),
            );
        }
        let workflow = workflow::compile(source, profile, &mut Context::ordinary())?;
        let request: Value = if request.trim().is_empty() {
            json!({})
        } else {
            match serde_json::from_str(request) {
                Ok(value) => value,
                Err(error) => return fail("REQUEST", "", format!("request is not JSON: {error}")),
            }
        };
        decide(
            &workflow,
            &At {
                value: &request,
                path: String::new(),
            },
        )
    }));
    result_json(
        attempt
            .unwrap_or_else(|_| fail("INTERNAL", "", "the workflow decision stopped unexpectedly")),
    )
}

fn step_view(request: &At<'_>) -> Outcome<(String, bool)> {
    Ok((
        request.child("step")?.text()?.to_owned(),
        request.child("entering")?.flag()?,
    ))
}

const STEP_RULES: Rules<'static> = &[
    ("/steps", "/step"),
    ("/entry", "/entering"),
    ("/record", "/snapshot"),
    ("/runState", "/snapshot"),
];

pub fn admit(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        request.only(&["candidates", "history", "now"])?;
        let mut candidates = Vec::new();
        for row in request.child("candidates")?.items()? {
            row.only(&["record", "enrollmentId"])?;
            candidates.push((
                row.child("record")?.text()?.to_owned(),
                row.child("enrollmentId")?.text()?.to_owned(),
            ));
        }
        let mut history = Vec::new();
        for row in request.child("history")?.items()? {
            row.only(&["enrollment", "terminalAt"])?;
            let terminal = row
                .optional("terminalAt")
                .map(|member| instant(&member))
                .transpose()?;
            history.push((enrollment(&row.child("enrollment")?)?, terminal));
        }
        let now = instant(&request.child("now")?)?;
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
        let admissions = core(workflow.admit_batch(&borrowed, &rows, &now), &[], "")?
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
            .map(|(version, digest)| json!({"version": version, "sourceDigest": digest}))
            .collect::<Vec<_>>();
        Ok(json!({"admissions": admissions, "retainedVersions": retained}))
    })
}

pub fn initial_run_state(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        request.only(&[])?;
        Ok(json!({"runState": record_json(&workflow.initial_run_state())}))
    })
}

pub fn snapshot_with_run_state(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        request.only(&["record", "runState"])?;
        let record = record(&request.child("record")?)?;
        let state = optional_record(request, "runState")?;
        let snapshot = core(workflow.snapshot_with_run_state(&record, &state), &[], "")?;
        Ok(json!({"snapshot": record_json(&snapshot)}))
    })
}

pub fn matching_guard(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        request.only(&["step", "entering", "snapshot", "fresh"])?;
        let (step, entering) = step_view(request)?;
        let snapshot = record(&request.child("snapshot")?)?;
        let fresh = optional_record(request, "fresh")?;
        let rules: Rules<'_> = &[
            ("/effectFacts", "/fresh"),
            ("/steps", "/step"),
            ("/entry", "/entering"),
            ("/record", "/snapshot"),
            ("/runState", "/snapshot"),
        ];
        let matched = core(
            workflow.matching_guard(&step, entering, &snapshot, &fresh),
            rules,
            "",
        )?;
        Ok(json!({"match": matched.map(|guard| json!({"index": guard.index, "exit": guard.exit}))}))
    })
}

pub fn branch_destination(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        request.only(&["step", "entering", "snapshot"])?;
        let (step, entering) = step_view(request)?;
        let snapshot = record(&request.child("snapshot")?)?;
        let next = core(
            workflow.branch_destination(&step, entering, &snapshot),
            STEP_RULES,
            "",
        )?;
        Ok(json!({"next": next}))
    })
}

pub fn prepare_set(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        request.only(&["step", "entering", "snapshot"])?;
        let (step, entering) = step_view(request)?;
        let snapshot = record(&request.child("snapshot")?)?;
        let decision = core(
            workflow.prepare_set(&step, entering, &snapshot),
            STEP_RULES,
            "",
        )?;
        Ok(match decision {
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

fn effect_request(at: &At<'_>) -> Outcome<EffectRequest> {
    at.only(&["step", "entering", "record", "fresh", "enrollment"])?;
    let (step, entering) = step_view(at)?;
    Ok(EffectRequest {
        step,
        entering,
        record: record(&at.child("record")?)?,
        fresh: optional_record(at, "fresh")?,
        enrollment: enrollment(&at.child("enrollment")?)?,
    })
}

const EFFECT_RULES: Rules<'static> = &[
    ("/effectFacts", "/fresh"),
    ("/steps", "/step"),
    ("/entry", "/entering"),
    ("/runState", "/record"),
];

fn invocation<'w>(
    workflow: &'w CompiledWorkflow,
    request: &EffectRequest,
    prefix: &str,
) -> Outcome<Result<EffectInvocation<'w>, &'w str>> {
    let decision = core(
        workflow.prepare_effect(
            &request.step,
            request.entering,
            &request.record,
            &request.fresh,
            &request.enrollment,
        ),
        EFFECT_RULES,
        prefix,
    )?;
    Ok(match decision {
        EffectDecision::Suppressed(exit) => Err(exit),
        EffectDecision::Invocation(invocation) => Ok(invocation),
    })
}

pub fn prepare_effect(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        let effect = effect_request(request)?;
        Ok(match invocation(workflow, &effect, "")? {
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
                "durable": durable_intent_json(&intent.durable()),
            }),
        })
    })
}

const INTENT_FORMAT: &str = "umf.workflow.intent/1";
const REGISTRATION_FORMAT: &str = "umf.workflow.wait-registration/1";
const INTERVENTION_FORMAT: &str = "umf.workflow.intervention/1";

fn record_digest(parts: &Value) -> String {
    workflow::digest(&serde_json::to_vec(parts).expect("durable record parts are JSON"))
}

fn pin_parts(value: &Enrollment) -> Value {
    json!([
        value.workflow,
        value.version,
        value.source_digest,
        value.record,
        value.id
    ])
}

fn intent_digest(intent: &DurableIntent) -> String {
    record_digest(&json!([
        INTENT_FORMAT,
        intent.identity,
        intent.body_digest,
        intent.action,
        intent.action_revision
    ]))
}

fn durable_intent_json(intent: &DurableIntent) -> Value {
    json!({
        "format": INTENT_FORMAT,
        "identity": intent.identity,
        "bodyDigest": intent.body_digest,
        "action": intent.action,
        "actionRevision": intent.action_revision,
        "digest": intent_digest(intent),
    })
}

fn format_tag(at: &At<'_>, format: &str) -> Outcome<()> {
    at.object()?;
    let tag = at.child("format")?;
    if tag.text()? != format {
        return fail(
            "FORMAT",
            &tag.path,
            format!("unsupported record format; expected {format}"),
        );
    }
    Ok(())
}

fn verified(at: &At<'_>, expected: impl FnOnce() -> String) -> Outcome<()> {
    let digest = at.child("digest")?;
    if digest.text()? != expected() {
        return fail(
            "INTEGRITY",
            &digest.path,
            "record digest does not match its members",
        );
    }
    Ok(())
}

fn durable_intent(at: &At<'_>) -> Outcome<DurableIntent> {
    format_tag(at, INTENT_FORMAT)?;
    at.only(&[
        "format",
        "identity",
        "bodyDigest",
        "action",
        "actionRevision",
        "digest",
    ])?;
    let intent = DurableIntent {
        identity: at.child("identity")?.text()?.to_owned(),
        body_digest: at.child("bodyDigest")?.text()?.to_owned(),
        action: at.child("action")?.text()?.to_owned(),
        action_revision: at.child("actionRevision")?.text()?.to_owned(),
    };
    verified(at, || intent_digest(&intent))?;
    Ok(intent)
}

pub fn compare_effect(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        request.only(&["current", "original", "retry"])?;
        let original = durable_intent(&request.child("original")?)?;
        let current = effect_request(&request.child("current")?)?;
        let retry = match request.optional("retry") {
            None => None,
            Some(retry) => {
                retry.only(&["outcome", "retriesSoFar", "reconciled", "wasAccepted"])?;
                Some((
                    retry.child("outcome")?.text()?.to_owned(),
                    u16::try_from(retry.child("retriesSoFar")?.count(u64::from(u16::MAX))?)
                        .expect("bounded by u16::MAX"),
                    retry.child("reconciled")?.flag()?,
                    retry.child("wasAccepted")?.flag()?,
                ))
            }
        };
        let current = match invocation(workflow, &current, "/current")? {
            Ok(intent) => intent,
            Err(exit) => {
                return fail(
                    "SUPPRESSED",
                    "/current",
                    format!("guards route this step to {exit}; there is no effect to compare"),
                )
            }
        };
        let replay = match current.against_durable(&original) {
            Replay::DifferentIdentity => "differentIdentity",
            Replay::SameBody => "sameBody",
            Replay::ConflictingBody => "conflictingBody",
        };
        let permits = match retry {
            None => Value::Null,
            Some((outcome, retries, reconciled, accepted)) => json!(core(
                current.permits_retry_of(&original, &outcome, retries, reconciled, accepted),
                &[("/outcome", "/retry/outcome")],
                "",
            )?),
        };
        Ok(json!({"replay": replay, "permitsRetry": permits}))
    })
}

struct Observation {
    at: Rfc3339ExactInstant,
    kind: String,
    id: Option<String>,
    output: Option<Scalar>,
}

pub fn observe_effect(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        request.only(&["step", "at", "enrollment", "observations"])?;
        let step = request.child("step")?;
        let begun = instant(&request.child("at")?)?;
        let pin = enrollment(&request.child("enrollment")?)?;
        let mut observations = Vec::new();
        for row in request.child("observations")?.items()? {
            row.only(&["at", "kind", "id", "output"])?;
            let at = instant(&row.child("at")?)?;
            let kind = row.child("kind")?;
            let (id, output) = match kind.text()? {
                "outcome" => (
                    Some(row.child("id")?.text()?.to_owned()),
                    Some(scalar(&row.child("output")?)?),
                ),
                "acceptance" | "watermark" => {
                    for member in ["id", "output"] {
                        if row.optional(member).is_some() {
                            return fail(
                                "REQUEST",
                                &row.member_path(member),
                                "only an outcome observation carries this member",
                            );
                        }
                    }
                    (None, None)
                }
                _ => return fail("REQUEST", &kind.path, "unsupported observation kind"),
            };
            observations.push(Observation {
                at,
                kind: kind.text()?.to_owned(),
                id,
                output,
            });
        }
        let intent = core(workflow.resume_effect(step.text()?, &pin), STEP_RULES, "")?;
        let mut window = core(
            intent.begin_await(&begun),
            &[("/effect", "/step"), ("/timeout", "/at")],
            "",
        )?;
        let deadline = deadline_json(window.deadline());
        let mut resolutions = Vec::new();
        for (index, observed) in observations.iter().enumerate() {
            let observation = match (observed.kind.as_str(), &observed.id, &observed.output) {
                ("outcome", Some(id), Some(output)) => EffectObservation::Outcome { id, output },
                ("acceptance", ..) => EffectObservation::Acceptance,
                _ => EffectObservation::Watermark,
            };
            let base = format!("/observations/{index}");
            let (time, id, output, kind) = (
                format!("{base}/at"),
                format!("{base}/id"),
                format!("{base}/output"),
                format!("{base}/kind"),
            );
            let rules: Rules<'_> = &[
                ("/time", &time),
                ("/outcome", &id),
                ("/output", &output),
                ("/kind", &kind),
            ];
            let resolution = core(window.observe(&observed.at, observation), rules, "")?;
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
        Ok(json!({"deadline": deadline, "resolutions": resolutions}))
    })
}

pub fn register_wait(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        request.only(&[
            "step",
            "entering",
            "record",
            "enrollment",
            "ordinal",
            "previous",
            "registered",
        ])?;
        let (step, entering) = step_view(request)?;
        let record = record(&request.child("record")?)?;
        let pin = enrollment(&request.child("enrollment")?)?;
        let ordinal = request.child("ordinal")?.count(SAFE_INTEGER)?;
        let previous = instant(&request.child("previous")?)?;
        let registered = instant(&request.child("registered")?)?;
        let rules: Rules<'_> = &[
            ("/steps", "/step"),
            ("/entry", "/entering"),
            ("/for", "/previous"),
            ("/until", "/step"),
            ("/key", "/record"),
            ("/runState", "/record"),
        ];
        let wait = core(
            workflow.register_wait(
                &step,
                entering,
                &record,
                &pin,
                ordinal,
                &previous,
                &registered,
            ),
            rules,
            "",
        )?;
        Ok(match wait {
            RegisterWait::Suppressed(exit) => json!({"kind": "suppressed", "exit": exit}),
            RegisterWait::Registered(wait) => json!({
                "kind": "registered",
                "deadline": deadline_json(wait.deadline()),
                "registration": {
                    "format": REGISTRATION_FORMAT,
                    "step": step,
                    "enrollment": enrollment_json(&pin),
                    "ordinal": ordinal,
                    "previous": instant_json(&previous),
                    "registered": instant_json(&registered),
                    "key": wait.correlation_key().map(scalar_json),
                    "digest": registration_digest(
                        &step,
                        &pin,
                        ordinal,
                        instant_json(&previous),
                        instant_json(&registered),
                        wait.correlation_key(),
                    ),
                },
            }),
        })
    })
}

fn scalar_part(value: &Scalar) -> Value {
    match value {
        Scalar::Boolean(flag) => json!(["boolean", flag]),
        Scalar::Text(text) => json!(["text", text]),
        Scalar::Integer(integer) => json!(["integer", integer.to_string()]),
        Scalar::Duration(duration) => json!(["duration", duration.canonical_nanoseconds()]),
        Scalar::Instant(instant) => json!(["instant", instant_json(instant)]),
    }
}

fn registration_digest(
    step: &str,
    pin: &Enrollment,
    ordinal: u64,
    previous: Value,
    registered: Value,
    key: Option<&Scalar>,
) -> String {
    record_digest(&json!([
        REGISTRATION_FORMAT,
        step,
        pin_parts(pin),
        ordinal,
        previous,
        registered,
        key.map(scalar_part)
    ]))
}

struct WaitEventRow {
    kind: String,
    id: String,
    key: Scalar,
    enrollment: Option<Enrollment>,
    at: Rfc3339ExactInstant,
    ordinal: u64,
}

fn event_row(at: &At<'_>) -> Outcome<WaitEventRow> {
    at.only(&["kind", "id", "key", "enrollment", "at", "ordinal"])?;
    Ok(WaitEventRow {
        kind: at.child("kind")?.text()?.to_owned(),
        id: at.child("id")?.text()?.to_owned(),
        key: scalar(&at.child("key")?)?,
        enrollment: at
            .optional("enrollment")
            .map(|member| enrollment(&member))
            .transpose()?,
        at: instant(&at.child("at")?)?,
        ordinal: at.child("ordinal")?.count(SAFE_INTEGER)?,
    })
}

pub fn resolve_wait(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        request.only(&["registration", "calls"])?;
        let registration = request.child("registration")?;
        format_tag(&registration, REGISTRATION_FORMAT)?;
        registration.only(&[
            "format",
            "digest",
            "step",
            "enrollment",
            "ordinal",
            "previous",
            "registered",
            "key",
        ])?;
        let step = registration.child("step")?;
        let pin = enrollment(&registration.child("enrollment")?)?;
        let ordinal = registration.child("ordinal")?.count(SAFE_INTEGER)?;
        let previous = instant(&registration.child("previous")?)?;
        let registered = instant(&registration.child("registered")?)?;
        let key = registration
            .optional("key")
            .map(|member| scalar(&member))
            .transpose()?;
        verified(&registration, || {
            registration_digest(
                step.value.as_str().unwrap_or_default(),
                &pin,
                ordinal,
                registration
                    .child("previous")
                    .map_or(Value::Null, |m| m.value.clone()),
                registration
                    .child("registered")
                    .map_or(Value::Null, |m| m.value.clone()),
                key.as_ref(),
            )
        })?;
        let mut calls = Vec::new();
        for call in request.child("calls")?.items()? {
            call.only(&["watermark", "events"])?;
            let watermark = instant(&call.child("watermark")?)?;
            let events = call
                .child("events")?
                .items()?
                .iter()
                .map(event_row)
                .collect::<Outcome<Vec<_>>>()?;
            calls.push((watermark, events));
        }
        let rules: Rules<'_> = &[
            ("/steps", "/registration/step"),
            ("/previous", "/registration/previous"),
            ("/for", "/registration/previous"),
            ("/until", "/registration/step"),
            ("/key", "/registration/key"),
            ("/enrollment", "/registration/enrollment"),
        ];
        let mut wait = core(
            workflow.resume_wait(
                step.text()?,
                key.as_ref(),
                &pin,
                ordinal,
                &previous,
                &registered,
            ),
            rules,
            "",
        )?;
        let deadline = deadline_json(wait.deadline());
        let mut decisions = Vec::new();
        for (index, (watermark, events)) in calls.iter().enumerate() {
            let events: Vec<Event<'_>> = events
                .iter()
                .map(|row| Event {
                    kind: &row.kind,
                    id: &row.id,
                    key: &row.key,
                    enrollment: row.enrollment.as_ref(),
                    at: &row.at,
                    ordinal: row.ordinal,
                })
                .collect();
            let base = format!("/calls/{index}");
            let (mark, set) = (format!("{base}/watermark"), format!("{base}/events"));
            let rules: Rules<'_> = &[("/watermark", &mark), ("/events", &set), ("/wait", &base)];
            decisions.push(match core(wait.resolve(watermark, &events), rules, "")? {
                WaitDecision::Pending => json!({"status": "pending"}),
                WaitDecision::Event { id, next } => {
                    json!({"status": "event", "id": id, "next": next})
                }
                WaitDecision::Deadline(next) => json!({"status": "deadline", "next": next}),
            });
        }
        Ok(json!({
            "deadline": deadline,
            "decisions": decisions,
            "conflictingEventIds": wait.conflicting_event_ids().iter().collect::<Vec<_>>(),
        }))
    })
}

pub fn effect_outcome(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        request.only(&["step", "enrollment", "outcome", "output"])?;
        let step = request.child("step")?;
        let pin = enrollment(&request.child("enrollment")?)?;
        let outcome = request.child("outcome")?;
        let output = scalar(&request.child("output")?)?;
        let intent = core(workflow.resume_effect(step.text()?, &pin), STEP_RULES, "")?;
        let next = core(
            intent.reported_destination(outcome.text()?, &output),
            &[],
            "",
        )?;
        Ok(json!({"next": next}))
    })
}

struct InterventionRequest {
    id: String,
    enrollment: Enrollment,
    queued: bool,
    target: Option<CompiledWorkflow>,
}

fn intervention_request(at: &At<'_>) -> Outcome<InterventionRequest> {
    at.only(&["id", "enrollment", "queued", "target"])?;
    let target = match at.optional("target") {
        None => None,
        Some(target) => {
            target.only(&["source", "profile"])?;
            let source = target.child("source")?;
            let profile = target.child("profile")?;
            let compiled = workflow::compile(
                source.text()?.as_bytes(),
                profile.text()?,
                &mut Context::ordinary(),
            )
            .map_err(|error| {
                WorkflowError(
                    error
                        .0
                        .into_iter()
                        .map(|finding| Finding {
                            code: finding.code,
                            path: source.path.clone(),
                            message: format!("{}: {}", finding.path, finding.message),
                        })
                        .collect(),
                )
            })?;
            Some(compiled)
        }
    };
    Ok(InterventionRequest {
        id: at.child("id")?.text()?.to_owned(),
        enrollment: enrollment(&at.child("enrollment")?)?,
        queued: at.child("queued")?.flag()?,
        target,
    })
}

fn intervention(
    workflow: &CompiledWorkflow,
    request: &InterventionRequest,
    prefix: &str,
) -> Outcome<Intervention> {
    let rules: Rules<'_> = &[("/disposition", "/target")];
    core(
        workflow.prepare_intervention(
            &request.id,
            &request.enrollment,
            request.target.as_ref(),
            request.queued,
        ),
        rules,
        prefix,
    )
}

fn intervention_target(intervention: &Intervention) -> Option<&Enrollment> {
    match &intervention.kind {
        InterventionKind::Cancel => None,
        InterventionKind::Repin(target) => Some(target),
    }
}

fn intervention_digest(intervention: &Intervention) -> String {
    record_digest(&json!([
        INTERVENTION_FORMAT,
        intervention.id,
        match intervention.kind {
            InterventionKind::Cancel => "cancel",
            InterventionKind::Repin(_) => "repin",
        },
        pin_parts(&intervention.original),
        intervention_target(intervention).map(pin_parts)
    ]))
}

fn intervention_json(intervention: &Intervention) -> Value {
    json!({
        "format": INTERVENTION_FORMAT,
        "id": intervention.id,
        "kind": match intervention.kind {
            InterventionKind::Cancel => "cancel",
            InterventionKind::Repin(_) => "repin",
        },
        "original": enrollment_json(&intervention.original),
        "target": intervention_target(intervention).map(enrollment_json),
        "digest": intervention_digest(intervention),
    })
}

pub fn prepare_intervention(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        let prepared = intervention_request(request)?;
        Ok(intervention_json(&intervention(workflow, &prepared, "")?))
    })
}

pub fn compare_intervention(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        request.only(&["current", "original"])?;
        let original = request.child("original")?;
        format_tag(&original, INTERVENTION_FORMAT)?;
        original.only(&["format", "id", "kind", "original", "target", "digest"])?;
        let kind = original.child("kind")?;
        let target = original
            .optional("target")
            .map(|member| enrollment(&member))
            .transpose()?;
        let stored = Intervention {
            id: original.child("id")?.text()?.to_owned(),
            original: enrollment(&original.child("original")?)?,
            kind: match (kind.text()?, target) {
                ("cancel", None) => InterventionKind::Cancel,
                ("repin", Some(target)) => InterventionKind::Repin(target),
                _ => {
                    return fail(
                        "REQUEST",
                        &kind.path,
                        "expected cancel without a target or repin with one",
                    )
                }
            },
        };
        verified(&original, || intervention_digest(&stored))?;
        let current = intervention_request(&request.child("current")?)?;
        let proposed = intervention(workflow, &current, "/current")?;
        Ok(json!({"replay": match proposed.against(&stored) {
            Replay::DifferentIdentity => "differentIdentity",
            Replay::SameBody => "sameBody",
            Replay::ConflictingBody => "conflictingBody",
        }}))
    })
}

pub fn suppression_write(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        request.only(&["event", "key"])?;
        let event = request.child("event")?;
        let key = scalar(&request.child("key")?)?;
        let write = core(workflow.suppression_write(event.text()?, &key), &[], "")?;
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

fn evidence(at: &At<'_>) -> Outcome<Evidence> {
    at.only(&[
        "profile",
        "property",
        "kind",
        "tool",
        "toolVersion",
        "definitionProfile",
        "definitionDigest",
        "bounds",
        "assumptions",
        "outcome",
    ])?;
    let profile = at.child("profile")?;
    if profile.text()? != EVIDENCE_PROFILE {
        return fail("EVIDENCE", &profile.path, "unsupported evidence profile");
    }
    let kind = at.child("kind")?;
    let kind = match kind.text()? {
        "static-check" => EvidenceKind::StaticCheck,
        "bounded-model-check" => EvidenceKind::BoundedModelCheck,
        "differential-test" => EvidenceKind::Differential,
        "mutation-control" => EvidenceKind::MutationControl,
        "runtime-run" => EvidenceKind::RuntimeRun,
        _ => return fail("EVIDENCE", &kind.path, "unsupported evidence kind"),
    };
    let outcome = at.child("outcome")?;
    let status = outcome.child("status")?;
    let outcome = match status.text()? {
        "passed" => {
            outcome.only(&["status"])?;
            EvidenceOutcome::Passed
        }
        "failed" => {
            outcome.only(&["status", "counterexample"])?;
            EvidenceOutcome::Failed {
                counterexample: outcome.child("counterexample")?.text()?.to_owned(),
            }
        }
        "inconclusive" => {
            outcome.only(&["status", "reason"])?;
            EvidenceOutcome::Inconclusive {
                reason: outcome.child("reason")?.text()?.to_owned(),
            }
        }
        _ => return fail("EVIDENCE", &status.path, "unsupported evidence status"),
    };
    let assumptions = at
        .child("assumptions")?
        .items()?
        .iter()
        .map(|item| item.text().map(str::to_owned))
        .collect::<Outcome<Vec<_>>>()?;
    Ok(Evidence {
        property: at.child("property")?.text()?.to_owned(),
        kind,
        tool: at.child("tool")?.text()?.to_owned(),
        tool_version: at.child("toolVersion")?.text()?.to_owned(),
        definition_digest: at.child("definitionDigest")?.text()?.to_owned(),
        profile: at.child("definitionProfile")?.text()?.to_owned(),
        bounds: at.child("bounds")?.text()?.to_owned(),
        assumptions,
        outcome,
    })
}

pub fn assess_evidence(source: &[u8], profile: &str, request: &str) -> String {
    run(source, profile, request, |workflow, request| {
        let record = evidence(request)?;
        let rules: Rules<'_> = &[("/profile", "/definitionProfile")];
        let status = match core(record.assess(workflow), rules, "")? {
            EvidenceStatus::Current(_) => "current",
            EvidenceStatus::Stale(_) => "stale",
        };
        let serialized = core(record.to_json(), rules, "")?;
        Ok(json!({"status": status, "outcome": serialized["outcome"]}))
    })
}
