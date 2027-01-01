# SPDX-License-Identifier: MIT OR Apache-2.0

from __future__ import annotations

import json
from typing import Any

from . import _rust

OPERATIONS = ("evaluate", "validate", "derive", "preview", "lower", "bind", "interpret", "samples", "checks")


def _call(operation: str, request: dict[str, Any]) -> Any:
    if not isinstance(request, dict):
        raise TypeError("An app request must be a dict")
    wire = json.dumps(_rust._wire({**request, "op": f"app/{operation}"}))
    envelope = _rust._rust_core.execute_codegen_wire(wire, "cooperative")
    return _rust._from_wire(json.loads(_rust._checked_envelope(envelope)))


def evaluate(request: dict[str, Any]) -> Any:
    return _call("evaluate", request)


def validate(request: dict[str, Any]) -> Any:
    return _call("validate", request)


def derive(request: dict[str, Any]) -> Any:
    return _call("derive", request)


def preview(request: dict[str, Any]) -> Any:
    return _call("preview", request)


def lower(request: dict[str, Any]) -> Any:
    return _call("lower", request)


def bind(request: dict[str, Any]) -> Any:
    return _call("bind", request)


def interpret(request: dict[str, Any]) -> Any:
    return _call("interpret", request)


def samples(request: dict[str, Any]) -> Any:
    return _call("samples", request)


def checks(request: dict[str, Any]) -> Any:
    return _call("checks", request)
