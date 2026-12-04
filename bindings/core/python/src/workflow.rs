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
