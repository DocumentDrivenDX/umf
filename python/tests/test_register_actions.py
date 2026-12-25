# SPDX-License-Identifier: MIT OR Apache-2.0
import json
from dataclasses import asdict
from pathlib import Path

import pytest
from umf import CodegenEngine, Registry, register_actions, validate_document
from umf._rust import UmfCoreError
from umf.rust_codegen import UmfCodegenError

CASES = json.loads((Path(__file__).resolve().parents[2] / "fixtures/action-registration/cases.json").read_text())


@pytest.fixture(scope="module")
def engine():
    return CodegenEngine.from_installed()


@pytest.mark.parametrize("case", CASES, ids=lambda case: case["name"])
def test_diagnostics_match_the_shared_case(engine, case):
    result = validate_document(case["document"], register_actions(Registry(), engine))
    assert [asdict(item) for item in result.diagnostics] == case["diagnostics"]


def test_repeat_registration_is_refused(engine):
    registry = register_actions(Registry(), engine)
    with pytest.raises(UmfCoreError) as refused:
        register_actions(registry, engine)
    assert refused.value.code == "DUPLICATE_VERSION"


def test_unfinished_check_raises(engine):
    registry = register_actions(Registry(), engine.with_deadline(lambda: 1, 0))
    with pytest.raises(UmfCoreError) as unfinished:
        validate_document(CASES[0]["document"], registry)
    assert unfinished.value.code == "DEADLINE"


def test_control_failure_in_an_engine_response_raises():
    class Exhausted:
        def _result(self, operation, request):
            raise UmfCodegenError({"code": "RESOURCE_LIMIT", "message": "Constraint map allocation failed"})

    with pytest.raises(UmfCoreError) as unfinished:
        validate_document(CASES[0]["document"], register_actions(Registry(), Exhausted()))
    assert unfinished.value.code == "RESOURCE_LIMIT"
