# SPDX-License-Identifier: MIT OR Apache-2.0
"""`app.checks` on PostgreSQL 18 through the ADR-010 database harness (SD-038 B4, CONTRACT-092, CONTRACT-093).

The document's checks become database cases (`app.checks`); `scripts/db-harness/run.py` runs them with the
provider in `app_checks_provider.py`, which loads the samples into the tables the lowered select rules deploy
and reads as each person through Weft, as `test_app_lower_native.py` does. The assert steps run now. An action
step that binds needs Weft's `tx/2` statement program (SD-038 B2), so its check is an expected failure that
turns into an error when B2 lands and the provider runs it.
"""
from __future__ import annotations

import importlib.util
import json
from pathlib import Path

import pytest
from umf import app

import app_checks_provider as provider
from test_app_lower_native import Deployed, admin, world  # noqa: F401 -- the module's PostgreSQL 18 fixtures

ROOT = Path(__file__).resolve().parents[3]
CHECKS = ROOT / "fixtures/app/checks/checks.cases.json"


def harness():
    spec = importlib.util.spec_from_file_location("umf_db_harness_run", ROOT / "scripts/db-harness/run.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def document() -> dict:
    return json.loads(CHECKS.read_text())["cases"][0]["input"]["document"]


def generated() -> dict:
    return app.checks({"document": document()})


def writes(case: dict) -> bool:
    return any("declared" in statement["action"] for statement in case["statements"])


def test_the_corpus_document_gives_the_cases_the_fixture_expects():
    assert generated() == json.loads(CHECKS.read_text())["cases"][0]["expect"]["result"]


@pytest.fixture(scope="module")
def results(world, tmp_path_factory):
    corpus = tmp_path_factory.mktemp("app-checks")
    (corpus / "checks.cases.json").write_text(json.dumps(
        {"profile": "umf.fixtures/1", "corpus": "app/checks-run", "version": "1", "cases": generated()["cases"]}))
    provider.configure(document(), lambda doc, lowered, rows: Deployed(world, doc, lowered, rows))
    try:
        return {result["case"].split("#")[1]: result
                for result in harness().run(world.info.dsn, corpus, "postgresql", {"actions": provider})}
    finally:
        provider.release()


@pytest.mark.parametrize("case", [pytest.param(case, id=case["id"]) for case in generated()["cases"]])
def test_each_check_runs_as_a_database_case(results, case, request):
    result = results[case["id"]]
    if writes(case):
        request.applymarker(pytest.mark.xfail(
            strict=True, raises=AssertionError,
            reason="needs Weft's tx/2 statement program (SD-038 B2, 'What B2 needs' in umf PR 465)"))
        if not result["pass"] and "NeedsWeftStatementProgram" not in result.get("error", ""):
            pytest.fail(f"expected the B2 refusal, got: {result.get('error') or result['differences']}")
    assert result["pass"], result.get("error") or result["differences"]
    assert "skipped" not in result


def test_a_check_with_a_handler_action_is_listed_and_not_run():
    listed = generated()["notLowered"]
    assert [entry["code"] for entry in listed] == ["APP_NOT_LOWERED"]
    assert all(case["id"] != "handler-check" for case in generated()["cases"])
