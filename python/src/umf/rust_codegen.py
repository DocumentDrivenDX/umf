# SPDX-License-Identifier: MIT OR Apache-2.0
"""Additive synchronous Rust compilation API with explicit immutable resources."""
from __future__ import annotations

import json
import math
import sys
import time
from collections.abc import Callable
from typing import Any

from ._rust import (
    UmfCoreError,
    _checked_envelope,
    _from_wire,
    _raise_native,
    _rust_core,
    _wire,
)


class UmfCodegenError(ValueError):
    def __init__(self, failure: dict[str, Any]) -> None:
        super().__init__(failure["message"])
        self.code = failure["code"]
        for key in ("path", "pointer"):
            if key in failure:
                setattr(self, key, failure[key])


class CodegenEngine:
    """Compile using the shared Rust engine; artifact data cannot install code."""

    def __init__(self, resources: Any, *, profile: str = "cooperative", max_work: int | None = None,
                 meter: Callable[[int], None] | None = None, is_cancelled: Callable[[], bool] | None = None,
                 now: Callable[[], int] | None = None, deadline_ms: int | None = None,
                 resource_mode: str | None = None) -> None:
        if resource_mode is not None and (type(resource_mode) is not str or resource_mode != "retained-native/1"):
            raise ValueError("Unknown codegen resource mode")
        if profile not in ("cooperative", "hard-isolated"):
            raise ValueError("Unknown resource profile")
        if profile == "hard-isolated":
            raise UmfCoreError("RESOURCE_PROFILE_UNAVAILABLE", "HardIsolated resource profile is unavailable")
        for name, value in (("max_work", max_work), ("deadline_ms", deadline_ms)):
            if value is not None and (type(value) is not int or value < 0 or value > sys.maxsize):
                raise ValueError(f"{name} must be a non-negative machine integer")
        for name, callback in (("meter", meter), ("is_cancelled", is_cancelled), ("now", now)):
            if callback is not None and not callable(callback):
                raise TypeError(f"{name} must be callable")
        if deadline_ms is not None and now is None:
            raise ValueError("now is required with deadline_ms")
        work = _host_work(max_work, meter, is_cancelled, now, deadline_ms)
        if type(resources) is not dict:
            raise TypeError("Engine resources must be a plain dict")
        names = ("coreSchema", "referenceSchema", "packageSchema", "constraints", "domainPolicy", "tablesPackage", "actionsPackage", "bindingPackage", "stableBindingPackage")
        work(1)
        if any(type(name) is not str or name not in names + ("sagaPackage",) for name in resources):
            raise TypeError("Unknown explicit codegen resource")
        for name in names:
            if name not in resources:
                raise TypeError(f"Missing explicit codegen resource {name}")
        if resource_mode == "retained-native/1":
            controls = (profile, max_work, meter, is_cancelled, now, deadline_ms)
            control = _native_control(work)
            try:
                retained = _rust_core.create_codegen_resources(resources, control)
            except ValueError as error:
                if control.failure is not None:
                    raise control.failure
                if isinstance(error, UmfCoreError):
                    raise
                work(len(str(error)))
                _raise_native(error)
            # No handle is published until every construction-phase control passes.
            work(0)
            self._retained_resources = retained
            self._resource_mode = resource_mode
            self._controls = controls
            return
        snapshot = {name: _from_wire(_wire(resources[name], max_depth=128, max_values=1_000_000, work=work), work) for name in names}
        if "sagaPackage" in resources:
            snapshot["sagaPackage"] = _from_wire(_wire(resources["sagaPackage"], max_depth=128, max_values=1_000_000, work=work), work)
        controls = (profile, max_work, meter, is_cancelled, now, deadline_ms)
        self._resource_mode = None
        self._resources = _wire(snapshot, max_depth=256, max_values=sys.maxsize, work=work)
        self._resource_serialization_work = _serialization_bound(self._resources, work)
        self._controls = (profile, max_work, meter, is_cancelled, now, deadline_ms)
        self._has_controls = any(value is not None for value in self._controls[1:])

    @classmethod
    def from_installed(cls, *, profile: str = "cooperative", max_work: int | None = None,
                       meter: Callable[[int], None] | None = None,
                       is_cancelled: Callable[[], bool] | None = None,
                       now: Callable[[], int] | None = None,
                       deadline_ms: int | None = None,
                       clock_stride: int = 1) -> "CodegenEngine":
        """Construct from the qualified installed-canonical/1 DATA cohort only."""
        if cls is not CodegenEngine:
            raise TypeError("Installed resources require the concrete CodegenEngine factory")
        if profile not in ("cooperative", "hard-isolated"):
            raise ValueError("Unknown resource profile")
        if profile == "hard-isolated":
            raise UmfCoreError("RESOURCE_PROFILE_UNAVAILABLE", "HardIsolated resource profile is unavailable")
        for name, value in (("max_work", max_work), ("deadline_ms", deadline_ms)):
            if value is not None and (type(value) is not int or value < 0 or value > sys.maxsize):
                raise ValueError(f"{name} must be a non-negative machine integer")
        for name, callback in (("meter", meter), ("is_cancelled", is_cancelled), ("now", now)):
            if callback is not None and not callable(callback):
                raise TypeError(f"{name} must be callable")
        if deadline_ms is not None and now is None:
            raise ValueError("now is required with deadline_ms")
        work = _host_work(max_work, meter, is_cancelled, now, deadline_ms, clock_stride)
        work(1)  # admit the new factory/report control carrier before creating it
        control = _native_control(work)
        try:
            retained = _rust_core.create_installed_codegen_resources(control)
        except ValueError as error:
            if control.failure is not None:
                raise control.failure
            if isinstance(error, UmfCoreError):
                raise
            work(len(str(error)))
            _raise_native(error)
        # Pre-admit the facade object/attribute and controls-tuple publication.
        # The final zero check may refuse before any public engine escapes.
        work(10)
        controls = (profile, max_work, meter, is_cancelled, now, deadline_ms)
        engine = object.__new__(CodegenEngine)
        engine._retained_resources = retained
        engine._resource_mode = "installed-canonical/1"
        engine._controls = controls
        engine._clock_stride = clock_stride
        work(0)
        return engine

    def with_deadline(self, now: Callable[[], int], deadline_ms: int, clock_stride: int = 1) -> "CodegenEngine":
        """Share this engine's retained resources under a new clock and deadline.

        The clock is read once per ``clock_stride`` native work charges.
        """
        if getattr(self, "_resource_mode", None) != "installed-canonical/1":
            raise UmfCoreError("REQUEST", "Only an installed canonical engine can be rebound")
        if (not callable(now) or type(deadline_ms) is not int or not 0 <= deadline_ms <= sys.maxsize
                or type(clock_stride) is not int or clock_stride < 1):
            raise ValueError("now must be callable, deadline_ms a non-negative machine integer and clock_stride positive")
        engine = object.__new__(CodegenEngine)
        engine._retained_resources = self._retained_resources
        engine._resource_mode = self._resource_mode
        engine._controls = (self._controls[0], None, None, None, now, deadline_ms)
        engine._clock_stride = clock_stride
        return engine

    def resource_source_manifest(self) -> dict:
        """Return paid provenance, never an admission or schema-validity proof."""
        if self._resource_mode != "installed-canonical/1":
            raise UmfCoreError("REQUEST", "Installed canonical source manifest is unavailable")
        retained = getattr(self, "_retained_resources", None)
        if type(retained) is not getattr(_rust_core, "_CodegenResources", None):
            raise UmfCoreError("REQUEST", "Installed canonical source manifest is unavailable")
        profile, max_work, meter, is_cancelled, now, deadline_ms = self._controls
        work = _host_work(max_work, meter, is_cancelled, now, deadline_ms)
        work(1)  # admit the new factory/report control carrier before creating it
        control = _native_control(work)
        try:
            response = retained.resource_source_manifest(control)
        except ValueError as error:
            if control.failure is not None:
                raise control.failure
            if isinstance(error, UmfCoreError):
                raise
            work(len(str(error)))
            _raise_native(error)
        work(len(response))
        wire = _checked_envelope(response)
        work(len(wire))
        result = _from_wire(json.loads(wire), work)
        work(0)
        return result

    def call(self, operation: str, request: Any) -> Any:
        """Return the complete compiler outcome, including semantic refusals."""
        if type(operation) is not str:
            raise TypeError("Codegen operation must be a string")
        profile, max_work, meter, is_cancelled, now, deadline_ms = self._controls
        work = _host_work(max_work, meter, is_cancelled, now, deadline_ms, getattr(self, "_clock_stride", 1))
        # The public inspection binding carrier also admits tuples. Charge the
        # immutable sequence copy within this same invocation before allocating.
        if operation == "inspectAccessViews" and type(request) is dict and type(request.get("bindings")) is tuple:
            work(len(request) + len(request["bindings"]))
            request = {**request, "bindings": list(request["bindings"])}
        envelope = _wire({"op": "codegen/" + operation}, max_depth=256, max_values=sys.maxsize, work=work)
        retained = self._resource_mode in ("retained-native/1", "installed-canonical/1")
        if not retained:
            envelope["members"].append({"key": [ord(c) for c in "resources"], "value": self._resources})
        envelope["members"].append({"key": [ord(c) for c in "request"], "value": _wire(request, max_depth=256, max_values=sys.maxsize, work=work)})
        native_control = _native_control(work)

        try:
            # The shared work closure spans host admission, Rust and host result copies.
            if not retained:
                work(self._resource_serialization_work)
            work(_serialization_bound(envelope, work, skip=None if retained else self._resources))
            serialized = json.dumps(envelope, separators=(",", ":"))
            if retained:
                response = self._retained_resources.execute_wire(serialized, native_control)
            else:
                response = (_rust_core.execute_codegen_wire(serialized, profile, None, None, None, None, None, native_control)
                            if self._has_controls else _rust_core.execute_codegen_wire(serialized, profile))
        except ValueError as error:
            if retained and native_control.failure is not None:
                raise native_control.failure
            if retained:
                if isinstance(error, UmfCoreError):
                    raise
                work(len(str(error)))
            _raise_native(error)
        work(len(response))
        wire = _checked_envelope(response)
        work(len(wire))
        result = _from_wire(json.loads(wire), work)
        if retained:
            work(0)
        return result

    def _result(self, operation: str, request: Any) -> Any:
        response = self.call(operation, request)
        if not response["ok"]:
            raise UmfCodegenError(response["error"])
        return response["result"]

    def evaluate_action_rule(self, document: Any, action: Any, rule: Any,
                             phase: str, state: Any) -> bool:
        """Compile and evaluate a declared rule through the shared Rust kernel."""
        return self._result("evaluateActionRule", {
            "document": document, "action": action, "rule": rule,
            "phase": phase, "state": state})

    def inspect_sagas(self, source: Any) -> Any:
        return self._result("inspectSagas", {"source": source})

    def declare_saga(self, source: Any, module: str, definition: Any) -> Any:
        return self._result("declareSaga", {"source": source, "module": module, "definition": definition})

    def edit_saga(self, source: Any, identity: Any, replacement: Any) -> Any:
        return self._result("editSaga", {"source": source, "identity": identity, "replacement": replacement})

    def assess_saga(self, source: Any, identity: Any, capabilities: Any) -> Any:
        return self._result("assessSaga", {"source": source, "identity": identity, "capabilities": capabilities})

    def generate_python_client(self, request: Any) -> Any:
        return self._result("generatePythonClient", request)

    def compile_table_deployment(self, request: Any) -> Any:
        return self._result("compileTableDeployment", request)

    def verify_table_deployment(self, bundle: Any) -> Any:
        return self._result("verifyTableDeployment", {"bundle": bundle})

    def compile_table_migration(self, request: Any) -> Any:
        return self._result("compileTableMigration", request)

    def verify_table_migration(self, plan: Any) -> Any:
        return self._result("verifyTableMigration", {"plan": plan})

    def discover_table_migration_changes(self, previous: Any, next: Any) -> Any:
        return self._result("discoverTableMigrationChanges", {"previous": previous, "next": next})["changes"]

    def normalize_row_scope(self, input: Any, context: Any) -> Any:
        return self._result("normalizeRowScope", {"input": input, "context": context})

    def inspect_access_views(self, document: Any, selected: Any, bindings: Any = (),
                             source_id: str = "logical") -> Any:
        """Return copied authored access records and their ordered diagnostics."""
        return self._result("inspectAccessViews", {
            "document": document, "selected": selected, "bindings": bindings, "sourceId": source_id})

    def generate_access_package(self, request: Any, profile: Any) -> Any:
        return self._result("generateAccessPackage", {"request": request, "profile": profile})

    def diff_access_packages(self, before: Any, after: Any) -> Any:
        return self._result("diffAccessPackages", {"before": before, "after": after})


def _native_control(work):
    # Optional phase labels are private diagnostic metadata, never budget credits.
    # The public meter still receives only the original positive work amounts.
    def control(amount, phase=None):
        try:
            work(amount)
        except UmfCoreError as error:
            control.failure = error
            return error.code, str(error), error.path
        return None
    control.failure = None
    return control


def _host_work(max_work, meter, is_cancelled, now, deadline_ms, clock_stride=1):
    if max_work is None and meter is None and is_cancelled is None and deadline_ms is not None and clock_stride > 1:
        countdown = clock_stride

        def deadline_work(amount):
            nonlocal countdown
            countdown -= 1
            if countdown and amount:
                return
            countdown = clock_stride
            try:
                time = now()
                if type(time) is not int or time < 0 or time > 2**64 - 1:
                    raise TypeError("now must return an unsigned 64-bit millisecond integer")
            except Exception as error:
                raise UmfCoreError("CLOCK_CAPABILITY", str(error)) from error
            if time > deadline_ms:
                raise UmfCoreError("DEADLINE", "Deadline elapsed")

        return deadline_work
    charged = 0
    calls = 0

    def work(amount):
        nonlocal charged, calls
        charged += amount
        calls += 1
        if max_work is not None and charged > max_work:
            raise UmfCoreError("RESOURCE_LIMIT", "Host work budget exceeded")
        if amount > 0 and meter is not None:
            try:
                meter(amount)
            except Exception as error:
                raise UmfCoreError("METER_FAILURE", str(error)) from error
        if is_cancelled is not None:
            try:
                cancelled = is_cancelled()
                if type(cancelled) is not bool:
                    raise TypeError("is_cancelled must return bool")
            except Exception as error:
                raise UmfCoreError("CANCELLATION_CAPABILITY", str(error)) from error
            if cancelled:
                raise UmfCoreError("CANCELLED", "Operation cancelled by host")
        if deadline_ms is not None and (amount == 0 or calls % clock_stride == 0):
            try:
                time = now()
                if type(time) is not int or time < 0 or time > 2**64 - 1:
                    raise TypeError("now must return an unsigned 64-bit millisecond integer")
            except Exception as error:
                raise UmfCoreError("CLOCK_CAPABILITY", str(error)) from error
            if time > deadline_ms:
                raise UmfCoreError("DEADLINE", "Deadline elapsed")

    return work


def _json_string_size(value: str, check_deadline, limit: int) -> int:
    size = 2
    for index, char in enumerate(value):
        if index % 4096 == 0:
            check_deadline()
        point = ord(char)
        size += 2 if char in ('"', "\\", "\b", "\f", "\n", "\r", "\t") else (
            6 if point < 0x20 or point > 0x7E and point <= 0xFFFF else
            12 if point > 0xFFFF else 1
        )
        if size > limit:
            raise ValueError("native request must be at most 32 MiB of JSON")
    return size


def _codegen_pointer(path) -> str:
    segments = []
    while path is not None:
        path, segment = path
        segment = str(segment)
        segments.append(segment.replace("~", "~0").replace("/", "~1"))
    return "".join("/" + segment for segment in reversed(segments))


def _admit_codegen_json(value: Any, deadline: float | None, max_bytes: int) -> None:
    """Mirror R3 `_wire` admission and preflight compact ensure_ascii JSON size."""
    def check_deadline() -> None:
        if deadline is not None and time.monotonic() >= deadline:
            raise UmfCoreError("DEADLINE", "Deadline elapsed")

    pending = [("value", value, None, 0)]
    count = 0
    encoded_size = 0
    while pending:
        check_deadline()
        kind, item, path, depth = pending.pop()
        if kind == "list-iterator":
            try:
                index, child = next(item)
            except StopIteration:
                continue
            pending.append((kind, item, path, depth))
            pending.append(("value", child, (path, index), depth + 1))
            continue
        if kind == "dict-iterator":
            try:
                key, child = next(item)
            except StopIteration:
                continue
            if type(key) is not str:
                raise UmfCoreError("UNSUPPORTED_KEY", "JSON object keys must be strings", _codegen_pointer(path))
            encoded_size += _json_string_size(key, check_deadline, max_bytes - encoded_size - 1) + 1
            pending.append((kind, item, path, depth))
            pending.append(("value", child, (path, key), depth + 1))
            if encoded_size > max_bytes:
                raise ValueError("native request must be at most 32 MiB of JSON")
            continue
        count += 1
        if count > sys.maxsize or depth > 256:
            raise UmfCoreError("LIMIT", "JSON structural limit exceeded", _codegen_pointer(path))
        if item is None or type(item) is bool:
            encoded_size += 4 if item is None else (4 if item else 5)
        elif type(item) is int:
            if item > 9_007_199_254_740_991 or item < -9_007_199_254_740_991:
                raise UmfCoreError("NUMBER", "Integer is outside the safe binary64 envelope", _codegen_pointer(path))
            encoded_size += len(json.dumps(item, separators=(",", ":")))
        elif type(item) is float:
            if not math.isfinite(item):
                raise ValueError("Out of range float values are not JSON compliant")
            encoded_size += len(json.dumps(item, separators=(",", ":")))
        elif type(item) is str:
            encoded_size += _json_string_size(item, check_deadline, max_bytes - encoded_size)
        elif type(item) is list:
            encoded_size += 2 + max(0, len(item) - 1)
            if len(item) * 2 + 1 > max_bytes:
                raise ValueError("native request must be at most 32 MiB of JSON")
            pending.append(("list-iterator", enumerate(item), path, depth))
        elif type(item) is dict:
            encoded_size += 2 + max(0, len(item) - 1)
            if len(item) * 5 + 1 > max_bytes:
                raise ValueError("native request must be at most 32 MiB of JSON")
            pending.append(("dict-iterator", iter(dict.items(item)), path, depth))
        else:
            raise UmfCoreError("UNSUPPORTED_VALUE", f"Unsupported Python value type: {type(item).__name__}", _codegen_pointer(path))
        if encoded_size > max_bytes:
            raise ValueError("native request must be at most 32 MiB of JSON")
    check_deadline()


def encode_codegen_cli_request_json(request: Any, *, deadline: float | None = None,
                                    max_bytes: int = 32 * 1024 * 1024) -> str:
    """Encode CLI JSON after R3-equivalent typed admission.

    The CLI's JSON parser reconstructs the core binary64 and UTF-16 value tree.
    A validation-only walk mirrors R3 Python ``_wire`` admission for supported
    types, keys, safe integers, paths, depth and value count; differential tests
    compare those decisions with ``_wire``. This avoids tagged UTF-16 unit
    arrays while checking compact JSON size and deadline before encoding.
    """
    _admit_codegen_json(request, deadline, max_bytes)
    return json.dumps(request, ensure_ascii=True, separators=(",", ":"), allow_nan=False)


def decode_codegen_cli_response_wire(response: str, *, deadline: float | None = None) -> Any:
    """Decode core-wire/1 with the R3 decoder and deadline-aware traversal.

    The caller bounds serialized input to 64 MiB. ``json.loads`` may amplify
    that input in parent memory and cannot be interrupted; traversal immediately
    checks the shared deadline after parsing and throughout conversion.
    """
    if type(response) is not str:
        raise TypeError("Native codegen CLI response must be text")
    def work(_amount: int) -> None:
        if deadline is not None and time.monotonic() >= deadline:
            raise UmfCoreError("DEADLINE", "Deadline elapsed")
    return _from_wire(json.loads(response), work)


def _serialization_bound(value, work, *, skip=None):
    """Bound compact ensure_ascii JSON growth before its serializer allocates.

    Only binding-created wire containers reach this helper. Cached resources
    keep their construction-time bound; each invocation still charges that
    bound before serializing them again.
    """
    pending = [value]
    bound = 0
    while pending:
        item = pending.pop()
        work(1)
        if skip is not None and item is skip:
            continue
        if type(item) is dict:
            work(len(item) * 2)
            bound += 2 + len(item) * 2
            for key, child in item.items():
                work(len(key))
                bound += 2 + 6 * len(key)
                pending.append(child)
        elif type(item) is list:
            work(len(item))
            bound += 2 + len(item)
            pending.extend(item)
        elif type(item) is str:
            work(len(item))
            bound += 2 + 6 * len(item)
        else:
            # Wire numbers are u16 units or finite IEEE carriers; this upper
            # bound also covers JSON booleans and null.
            bound += 32
    return bound
