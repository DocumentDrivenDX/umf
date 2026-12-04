// SPDX-License-Identifier: MIT OR Apache-2.0
use pyo3::prelude::*;
use umf_core_wire::workflow_binding;

#[pyfunction]
pub fn inspect_workflow_json(source: &[u8]) -> String {
    workflow_binding::inspect(source)
}

#[pyfunction]
pub fn compile_workflow_json(source: &[u8], profile: &str) -> String {
    workflow_binding::compile(source, profile)
}

#[pyfunction]
pub fn parse_elapsed_duration_json(token: &str) -> String {
    workflow_binding::elapsed_duration(token)
}

#[pyfunction]
pub fn admit_workflow_json(source: &[u8], profile: &str, request: &str) -> String {
    workflow_binding::admit(source, profile, request)
}

#[pyfunction]
pub fn initial_workflow_run_state_json(source: &[u8], profile: &str, request: &str) -> String {
    workflow_binding::initial_run_state(source, profile, request)
}

#[pyfunction]
pub fn snapshot_workflow_run_state_json(source: &[u8], profile: &str, request: &str) -> String {
    workflow_binding::snapshot_with_run_state(source, profile, request)
}

#[pyfunction]
pub fn match_workflow_guard_json(source: &[u8], profile: &str, request: &str) -> String {
    workflow_binding::matching_guard(source, profile, request)
}

#[pyfunction]
pub fn select_workflow_branch_json(source: &[u8], profile: &str, request: &str) -> String {
    workflow_binding::branch_destination(source, profile, request)
}

#[pyfunction]
pub fn prepare_workflow_set_json(source: &[u8], profile: &str, request: &str) -> String {
    workflow_binding::prepare_set(source, profile, request)
}

#[pyfunction]
pub fn prepare_workflow_effect_json(source: &[u8], profile: &str, request: &str) -> String {
    workflow_binding::prepare_effect(source, profile, request)
}

#[pyfunction]
pub fn compare_workflow_effect_json(source: &[u8], profile: &str, request: &str) -> String {
    workflow_binding::compare_effect(source, profile, request)
}

#[pyfunction]
pub fn observe_workflow_effect_json(source: &[u8], profile: &str, request: &str) -> String {
    workflow_binding::observe_effect(source, profile, request)
}

#[pyfunction]
pub fn resolve_workflow_wait_json(source: &[u8], profile: &str, request: &str) -> String {
    workflow_binding::resolve_wait(source, profile, request)
}

#[pyfunction]
pub fn prepare_workflow_suppression_json(source: &[u8], profile: &str, request: &str) -> String {
    workflow_binding::suppression_write(source, profile, request)
}

#[pyfunction]
pub fn assess_workflow_evidence_json(source: &[u8], profile: &str, request: &str) -> String {
    workflow_binding::assess_evidence(source, profile, request)
}

#[pyfunction]
pub fn register_workflow_wait_json(source: &[u8], profile: &str, request: &str) -> String {
    workflow_binding::register_wait(source, profile, request)
}

#[pyfunction]
pub fn prepare_workflow_intervention_json(source: &[u8], profile: &str, request: &str) -> String {
    workflow_binding::prepare_intervention(source, profile, request)
}

#[pyfunction]
pub fn compare_workflow_intervention_json(source: &[u8], profile: &str, request: &str) -> String {
    workflow_binding::compare_intervention(source, profile, request)
}

#[pyfunction]
pub fn check_workflow_effect_outcome_json(source: &[u8], profile: &str, request: &str) -> String {
    workflow_binding::effect_outcome(source, profile, request)
}
