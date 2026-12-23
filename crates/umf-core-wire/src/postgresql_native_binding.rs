use crate::postgresql_sql_binding;
use umf_core::{pg_query_native_ffi::NativePgQueryBackend, EngineError};

pub const PROFILE: &str = postgresql_sql_binding::PROFILE;

pub fn execute_wire(wire: &str) -> String {
    postgresql_sql_binding::execute_wire_with_backend_default(wire, &NativePgQueryBackend)
}

pub fn execute_wire_with_control(
    wire: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let backend = NativePgQueryBackend;
    postgresql_sql_binding::execute_wire_with_backend(wire, &backend, control)
}

pub fn execute_catalog_wire(wire: &str) -> String {
    crate::postgresql_catalog_binding::execute_wire_with_parser_backend_default(wire, &NativePgQueryBackend)
}

pub fn execute_catalog_wire_with_control(
    wire: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let backend = NativePgQueryBackend;
    crate::postgresql_catalog_binding::execute_wire_with_parser_backend(wire, &backend, control)
}
