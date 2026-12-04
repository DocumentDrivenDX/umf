// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::{json, Value};
use umf_core::{exact_duration, workflow, Context};

mod decisions;

pub fn inspect(source: &[u8]) -> String {
    let result = workflow::inspect(source, &mut Context::ordinary()).map(|inspection| {
        json!({
            "source": std::str::from_utf8(inspection.source()).expect("admitted UTF-8"),
            "complete": inspection.unchecked().is_empty(),
            "findings": findings(inspection.unchecked()),
        })
    });
    result_json(result)
}

pub fn compile(source: &[u8], profile: &str) -> String {
    let result = workflow::compile(source, profile, &mut Context::ordinary()).map(|prepared| {
        json!({
            "id": prepared.id(),
            "version": prepared.version(),
            "profile": prepared.profile(),
            "entry": prepared.entry(),
            "sourceDigest": prepared.digest(),
            // The digest of the lowered canonical definition, which evidence names.
            // `loweredDigest` is the unambiguous spelling; `definitionDigest` is its
            // original name and stays equal to it. An enrollment pin carries the source
            // digest instead (`sourceDigest`).
            "definitionDigest": prepared.lowered_digest(),
            "loweredDigest": prepared.lowered_digest(),
            "loweredSource": std::str::from_utf8(prepared.lowered_source()).expect("canonical UTF-8"),
            "effectRevisions": prepared.effect_revisions(),
            "steps": prepared.step_summaries().into_iter().map(|step| json!({
                "id": step.id,
                "kind": step.kind,
                "successors": step.successors,
                "disposition": step.disposition,
            })).collect::<Vec<_>>(),
        })
    });
    result_json(result)
}

pub fn elapsed_duration(token: &str) -> String {
    match exact_duration::ExactDuration::parse(token) {
        Ok(value) => json!({"ok": true, "value": {
            "profile": exact_duration::EXACT_DURATION_PROFILE,
            "originalText": token,
            "nanoseconds": value.canonical_nanoseconds(),
        }})
        .to_string(),
        Err(error) => json!({"ok": false, "findings": [{
            "code": "DURATION",
            "path": "",
            "message": error.to_string(),
        }]})
        .to_string(),
    }
}

pub use decisions::{
    admit, assess_evidence, branch_destination, compare_effect, compare_intervention,
    effect_outcome, initial_run_state, matching_guard, observe_effect, prepare_effect,
    prepare_intervention, prepare_set, register_wait, resolve_wait, snapshot_with_run_state,
    suppression_write, MAX_REQUEST_BYTES,
};

fn result_json(result: Result<Value, workflow::WorkflowError>) -> String {
    match result {
        Ok(value) => json!({"ok": true, "value": value}),
        Err(error) => json!({"ok": false, "findings": findings(&error.0)}),
    }
    .to_string()
}

fn findings(rows: &[workflow::Finding]) -> Vec<Value> {
    rows.iter()
        .map(|finding| {
            json!({
                "code": finding.code,
                "path": finding.path,
                "message": finding.message,
            })
        })
        .collect()
}
