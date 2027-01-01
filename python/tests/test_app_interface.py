# SPDX-License-Identifier: MIT OR Apache-2.0
import json
from pathlib import Path

import pytest

from umf import app

ROOT = Path(__file__).resolve().parents[2]
CASES = [
    (f"{path.relative_to(ROOT).as_posix()}#{case['id']}", case)
    for path in sorted((ROOT / "fixtures/app").rglob("*.cases.json"))
    for case in json.loads(path.read_text(encoding="utf-8"))["cases"]
    if case["kind"] == "operation"
]


def test_the_module_offers_every_app_operation():
    assert app.OPERATIONS == ("evaluate", "validate", "derive", "preview", "lower", "bind", "interpret", "samples", "checks")
    assert all(callable(getattr(app, name)) for name in app.OPERATIONS)


def test_app_fixture_cases_exist():
    assert {case["operation"] for _, case in CASES} == {f"app/{name}" for name in app.OPERATIONS}


@pytest.mark.parametrize("name,case", CASES, ids=[name for name, _ in CASES])
def test_the_python_module_returns_what_the_fixture_expects(name, case):
    observed = getattr(app, case["operation"].removeprefix("app/"))(case["input"])
    expect = case["expect"]
    if "result" in expect:
        assert observed == expect["result"]
    else:
        assert [(d["code"], d["path"]) for d in observed["diagnostics"]] == [(d["code"], d["path"]) for d in expect["diagnostics"]]


def test_a_request_that_is_not_an_object_is_refused():
    with pytest.raises(TypeError):
        app.evaluate([])
