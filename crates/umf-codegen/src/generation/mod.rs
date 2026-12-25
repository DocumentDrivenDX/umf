// SPDX-License-Identifier: MIT OR Apache-2.0

mod client;
pub(crate) mod python;
pub(crate) mod value;

use crate::resources::CodegenEngine;
use umf_core::{Context, EngineError, Value};

pub trait PythonClientHostReadV3 {
    fn read(&mut self, event: &str, argument: Option<&str>) -> Result<Value, EngineError>;
}

impl CodegenEngine<'_> {
    pub fn generate_python_client(
        &self,
        request: &Value,
        ctx: &mut Context<'_>,
    ) -> Result<Value, EngineError> {
        client::generate(self, request, ctx)
    }

    pub fn generate_python_client_host_v3(
        &self,
        host_read: &mut dyn PythonClientHostReadV3,
        ctx: &mut Context<'_>,
    ) -> Result<Value, EngineError> {
        client::generate_host_v3(self, host_read, ctx)
    }

    pub fn generate_python_client_host_v4(
        &self,
        host_read: &mut dyn PythonClientHostReadV3,
        ctx: &mut Context<'_>,
    ) -> Result<Value, EngineError> {
        client::generate_host_v4(self, host_read, ctx)
    }
}
