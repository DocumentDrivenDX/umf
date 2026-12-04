# SPDX-License-Identifier: MIT OR Apache-2.0
"""Python bridge for UMF workflow declarations (``umf.workflow`` 0.1.0, CONTRACT-910).

Every operation runs in the shared Rust core and mirrors the Node and browser WASM
bindings: inspection, profile-selected compilation and elapsed-duration parsing.
Python adds no workflow semantics. Results keep the binding's ``{"ok": ...}`` shape
and its camelCase member names. Consumers own clocks, scheduling, effect dispatch
and durable state; the pure decision functions of the Rust crate are not part of
the Node, WASM or Python binding surface.
"""

from __future__ import annotations

import json
from typing import (
    Final,
    Generic,
    Literal,
    NotRequired,
    TypeAlias,
    TypedDict,
    TypeVar,
    cast,
)

from . import _rust

_T = TypeVar("_T")

WorkflowProfile: TypeAlias = Literal["umf.workflow/1", "umf.workflow.correlated/1"]

PROFILE: Final = "umf.workflow/1"
CORRELATED_PROFILE: Final = "umf.workflow.correlated/1"
ELAPSED_DURATION_PROFILE: Final = "umf.exact-duration/1"


class WorkflowFinding(TypedDict):
    code: str
    path: str
    message: str


class WorkflowInspection(TypedDict):
    source: str
    complete: bool
    findings: list[WorkflowFinding]


class PreparedWorkflow(TypedDict):
    id: str
    version: str
    profile: WorkflowProfile
    entry: str
    sourceDigest: str
    definitionDigest: str
    loweredSource: str
    effectRevisions: list[tuple[str, str]]


class ElapsedDuration(TypedDict):
    profile: Literal["umf.exact-duration/1"]
    originalText: str
    nanoseconds: str


class WorkflowResult(TypedDict, Generic[_T]):
    """``ok`` is true with ``value`` present, or false with ``findings`` present."""

    ok: bool
    value: NotRequired[_T]
    findings: NotRequired[list[WorkflowFinding]]


def inspect_workflow(source: bytes) -> WorkflowResult[WorkflowInspection]:
    """Inspect the exact UTF-8 JSON source bytes; ``complete`` is false when findings remain."""
    return cast(
        "WorkflowResult[WorkflowInspection]",
        json.loads(_rust._rust_core.inspect_workflow_json(bytes(source))),
    )


def compile_workflow(source: bytes, profile: WorkflowProfile) -> WorkflowResult[PreparedWorkflow]:
    """Compile the exact source bytes under an explicitly selected profile."""
    return cast(
        "WorkflowResult[PreparedWorkflow]",
        json.loads(_rust._rust_core.compile_workflow_json(bytes(source), profile)),
    )


def parse_elapsed_duration(token: str) -> WorkflowResult[ElapsedDuration]:
    """Parse an exact elapsed-duration token into canonical nanoseconds (a decimal string)."""
    return cast(
        "WorkflowResult[ElapsedDuration]",
        json.loads(_rust._rust_core.parse_elapsed_duration_json(token)),
    )


class WorkflowEngine:
    """Namespace mirroring the TypeScript ``createWorkflowEngine`` object."""

    inspect_workflow = staticmethod(inspect_workflow)
    compile_workflow = staticmethod(compile_workflow)
    parse_elapsed_duration = staticmethod(parse_elapsed_duration)


def create_workflow_engine() -> WorkflowEngine:
    """Return the engine after proving the installed Rust extension carries the workflow profile."""
    if not hasattr(_rust._rust_core, "compile_workflow_json"):
        raise ImportError("RUST_WORKFLOW_PROFILE_MISSING")
    return WorkflowEngine()


__all__ = [
    "CORRELATED_PROFILE",
    "ELAPSED_DURATION_PROFILE",
    "PROFILE",
    "ElapsedDuration",
    "PreparedWorkflow",
    "WorkflowEngine",
    "WorkflowFinding",
    "WorkflowInspection",
    "WorkflowProfile",
    "WorkflowResult",
    "compile_workflow",
    "create_workflow_engine",
    "inspect_workflow",
    "parse_elapsed_duration",
]
