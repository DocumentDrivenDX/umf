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
    root = Path(root)
    cases = []
    for path in sorted(Path(root).rglob("*.cases.json")):
        document = json.loads(path.read_text(encoding="utf-8"))
        for case in document["cases"]:
            if "resources" in document and "resources" not in case:
                case = {**case, "resources": document["resources"]}
            if case["kind"] == "database":
                install = {name: document[name] for name in ("model", "rows", "teardown") if name in document}
                if install:
                    case = {**case, "install": install}
            if kind is None or case["kind"] == kind:
                cases.append((f"{path.relative_to(root).as_posix()}#{case['id']}", case))
    return cases


def corpora(root: Path) -> list[dict]:
    root = Path(root)
    found = []
    for path in sorted(Path(root).rglob("*.cases.json")):
        document = json.loads(path.read_text(encoding="utf-8"))
        found.append({"file": path.relative_to(root).as_posix(), "corpus": document.get("corpus"), "version": document.get("version")})
    return found


def carries_unsafe_integer(value) -> bool:
    if type(value) is int:
        return abs(value) > 9_007_199_254_740_991
    if isinstance(value, dict):
        return any(carries_unsafe_integer(member) for member in value.values())
    if isinstance(value, list):
        return any(carries_unsafe_integer(member) for member in value)
    return False


def untransportable_operation_cases(root: Path) -> list[str]:
    return [name for name, case in load_cases(root, "operation") if carries_unsafe_integer(case.get("input", {}))]


def run_operation_cases(root: Path) -> list[str]:
    failures = []
    for name, case in load_cases(root, "operation"):
        if carries_unsafe_integer(case.get("input", {})):
            continue
        report = compare(case, observe_operation(case))
        if not report["pass"]:
            failures.append(f"{name}: {report['differences']}")
    return failures


def needs(case: dict) -> set[str]:
    steps = [member for item in case.get("statements", []) for member in item.get("concurrent", [item])]
    return {name for name, key in (("lowerer", "lowered"), ("actions", "action")) if any(key in step for step in steps)}


def plan(cases: list[tuple[str, dict]], target: str, providers: frozenset[str] = frozenset()) -> tuple[list[tuple[str, dict]], list[dict]]:
    run, skipped = [], []
    for name, case in cases:
        targets = case.get("targets")
        missing = sorted(needs(case) - providers)
        if targets is not None and target not in targets:
            skipped.append({"case": name, "skipped": f"target {target} is not in {targets}"})
        elif missing:
            skipped.append({"case": name, "skipped": "needs " + " and ".join(f"--{name}" for name in missing) + ", which was not given"})
        else:
            run.append((name, case))
    return run, skipped
