// SPDX-License-Identifier: MIT OR Apache-2.0
use napi::bindgen_prelude::Buffer;
use napi_derive::napi;
use umf_core_wire::workflow_binding;

#[napi(js_name = "inspectWorkflowJson")]
pub fn inspect_workflow_json(source: Buffer) -> String {
    workflow_binding::inspect(&source)
}

#[napi(js_name = "compileWorkflowJson")]
pub fn compile_workflow_json(source: Buffer, profile: String) -> String {
    workflow_binding::compile(&source, &profile)
}

#[napi(js_name = "parseElapsedDurationJson")]
pub fn parse_elapsed_duration_json(token: String) -> String {
    workflow_binding::elapsed_duration(&token)
}

#[napi(js_name = "admitWorkflowJson")]
pub fn admit_workflow_json(source: Buffer, profile: String, request: String) -> String {
    workflow_binding::admit(&source, &profile, &request)
}

#[napi(js_name = "initialWorkflowRunStateJson")]
pub fn initial_workflow_run_state_json(source: Buffer, profile: String, request: String) -> String {
    workflow_binding::initial_run_state(&source, &profile, &request)
}

#[napi(js_name = "snapshotWorkflowRunStateJson")]
pub fn snapshot_workflow_run_state_json(
    source: Buffer,
    profile: String,
    request: String,
) -> String {
    workflow_binding::snapshot_with_run_state(&source, &profile, &request)
}

#[napi(js_name = "matchWorkflowGuardJson")]
pub fn match_workflow_guard_json(source: Buffer, profile: String, request: String) -> String {
    workflow_binding::matching_guard(&source, &profile, &request)
}

#[napi(js_name = "selectWorkflowBranchJson")]
pub fn select_workflow_branch_json(source: Buffer, profile: String, request: String) -> String {
    workflow_binding::branch_destination(&source, &profile, &request)
}

#[napi(js_name = "prepareWorkflowSetJson")]
pub fn prepare_workflow_set_json(source: Buffer, profile: String, request: String) -> String {
    workflow_binding::prepare_set(&source, &profile, &request)
}

#[napi(js_name = "prepareWorkflowEffectJson")]
pub fn prepare_workflow_effect_json(source: Buffer, profile: String, request: String) -> String {
    workflow_binding::prepare_effect(&source, &profile, &request)
}

#[napi(js_name = "compareWorkflowEffectJson")]
pub fn compare_workflow_effect_json(source: Buffer, profile: String, request: String) -> String {
    workflow_binding::compare_effect(&source, &profile, &request)
}

#[napi(js_name = "observeWorkflowEffectJson")]
pub fn observe_workflow_effect_json(source: Buffer, profile: String, request: String) -> String {
    workflow_binding::observe_effect(&source, &profile, &request)
}

#[napi(js_name = "resolveWorkflowWaitJson")]
pub fn resolve_workflow_wait_json(source: Buffer, profile: String, request: String) -> String {
    workflow_binding::resolve_wait(&source, &profile, &request)
}

#[napi(js_name = "prepareWorkflowSuppressionJson")]
pub fn prepare_workflow_suppression_json(
    source: Buffer,
    profile: String,
    request: String,
) -> String {
    workflow_binding::suppression_write(&source, &profile, &request)
}

#[napi(js_name = "assessWorkflowEvidenceJson")]
pub fn assess_workflow_evidence_json(source: Buffer, profile: String, request: String) -> String {
    workflow_binding::assess_evidence(&source, &profile, &request)
}

#[napi(js_name = "registerWorkflowWaitJson")]
pub fn register_workflow_wait_json(source: Buffer, profile: String, request: String) -> String {
    workflow_binding::register_wait(&source, &profile, &request)
}

#[napi(js_name = "prepareWorkflowInterventionJson")]
pub fn prepare_workflow_intervention_json(
    source: Buffer,
    profile: String,
    request: String,
) -> String {
    workflow_binding::prepare_intervention(&source, &profile, &request)
}

#[napi(js_name = "compareWorkflowInterventionJson")]
pub fn compare_workflow_intervention_json(
    source: Buffer,
    profile: String,
    request: String,
) -> String {
    workflow_binding::compare_intervention(&source, &profile, &request)
}

#[napi(js_name = "checkWorkflowEffectOutcomeJson")]
pub fn check_workflow_effect_outcome_json(
    source: Buffer,
    profile: String,
    request: String,
) -> String {
    workflow_binding::effect_outcome(&source, &profile, &request)
}
