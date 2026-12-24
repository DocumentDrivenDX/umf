# SPDX-License-Identifier: MIT OR Apache-2.0
"""The Python interface's one fixture loop: read cases, call, ask the core to compare."""
from __future__ import annotations

import json
from pathlib import Path

from umf._rust import _checked_envelope, _from_wire, _rust_core, _wire


def call(request: dict) -> str:
    return _rust_core.execute_codegen_wire(json.dumps(_wire(request)), "cooperative")


def compare(case: dict, observed) -> dict:
    envelope = call({"op": "fixtures/compare", "case": case, "observed": observed})
    return _from_wire(json.loads(_checked_envelope(envelope)))


ROOT = Path(__file__).resolve().parents[2]


def observe_operation(case: dict) -> str:
    resources = {name: json.loads((ROOT / path).read_text(encoding="utf-8")) for name, path in case.get("resources", {}).items()}
    return call({"op": case["operation"], **case.get("input", {}), **({"resources": resources} if resources else {})})


def load_cases(root: Path, kind: str | None = None) -> list[tuple[str, dict]]:
    cases = []
    for path in sorted(Path(root).rglob("*.cases.json")):
        document = json.loads(path.read_text(encoding="utf-8"))
        for case in document["cases"]:
            if "resources" in document and "resources" not in case:
                case = {**case, "resources": document["resources"]}
            if kind is None or case["kind"] == kind:
                cases.append((f"{path.name}#{case['id']}", case))
    return cases


def run_operation_cases(root: Path) -> list[str]:
    failures = []
    for name, case in load_cases(root, "operation"):
        report = compare(case, observe_operation(case))
        if not report["pass"]:
            failures.append(f"{name}: {report['differences']}")
    return failures


def plan(cases: list[tuple[str, dict]], target: str) -> tuple[list[tuple[str, dict]], list[dict]]:
    run, skipped = [], []
    for name, case in cases:
        targets = case.get("targets")
        if targets is None or target in targets:
            run.append((name, case))
        else:
            skipped.append({"case": name, "skipped": f"target {target} is not in {targets}"})
    return run, skipped
