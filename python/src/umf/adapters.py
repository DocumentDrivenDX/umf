# SPDX-License-Identifier: MIT OR Apache-2.0

from __future__ import annotations

import json
from typing import Any

from . import _rust
from .rust_iceberg_schema import _controls


def adapter_info(family: str) -> dict[str, Any]:
    if type(family) is not str:
        raise TypeError("family must be a string")
    response = _rust._rust_core.native_adapter_metadata(family)
    return _rust._from_wire(json.loads(_rust._checked_envelope(response)))


def execute_adapter(
    family: str,
    operation: str,
    /,
    *,
    max_work=None,
    meter=None,
    is_cancelled=None,
    now=None,
    deadline_ms=None,
    **fields: Any,
) -> Any:
    if type(operation) is not str:
        raise TypeError("operation must be a string")
    if "profile" in fields or "op" in fields:
        raise TypeError("profile and op are selected by the adapter interface")
    charge, host_work = _controls(max_work, meter, is_cancelled, now, deadline_ms)
    host_work(1)
    info = adapter_info(family)
    wire_operation = info["operations"].get(operation)
    if wire_operation is None:
        raise TypeError("Unknown operation for native adapter family")
    envelope = {"profile": info["profile"], "op": wire_operation}
    catalog = operation == "inspectDdd" and _rust.in_catalog_scope()
    max_values = 1_000_000 + 1 + len(envelope) if catalog else 100_000
    wire = json.dumps(_rust._wire({**envelope, **fields}, max_values=max_values, work=host_work),
                      ensure_ascii=True, separators=(",", ":"))
    has_controls = any(value is not None for value in
                       (max_work, meter, is_cancelled, now, deadline_ms))
    native_parser_ops = {
        "classifyDdlRecord", "verifyDdlKinds", "recoverDdlKinds", "facetCorrelate",
        "classifyKeys", "keyCorrelate", "verifyKeyClassification", "recoverKeySource",
        "classifyFacets", "verifyFacetClassification", "recoverFacetSource",
        "classifyRelationships", "verifyRelationshipClassification", "recoverRelationshipSource",
        "projectFieldWithNativeBackend", "projectRecordWithNativeBackend",
        "projectCardinalityWithNativeBackend", "projectNullabilityWithNativeBackend",
        "projectKeysWithNativeBackend", "projectFacetsWithNativeBackend",
        "recoverFieldWithNativeBackend", "recoverRecordWithNativeBackend",
        "recoverCardinalityWithNativeBackend", "recoverNullabilityWithNativeBackend",
        "recoverKeysWithNativeBackend", "recoverFacetsWithNativeBackend",
    }
    native_pg = (family == "postgresql" and operation in native_parser_ops
                 and "parser" not in fields
                 and hasattr(_rust._rust_core, "execute_postgresql_native_catalog_wire"))
    if native_pg:
        run = _rust._rust_core.execute_postgresql_native_catalog_wire
        response = run(wire, charge) if has_controls else run(wire)
    else:
        response = _rust._rust_core.execute_native_family_wire(
            family, wire, charge if has_controls else None, catalog)
    host_work(len(response))
    result = _rust._checked_envelope(response)
    host_work(len(result))
    return _rust._from_wire(json.loads(result), host_work)
