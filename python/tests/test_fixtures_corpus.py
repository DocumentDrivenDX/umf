# SPDX-License-Identifier: MIT OR Apache-2.0
"""The wheel's generic fixture loop over every operation case under fixtures/."""
import importlib.util
from pathlib import Path

_ROOT = Path(__file__).resolve().parents[2]
_SPEC = importlib.util.spec_from_file_location(
    "umf_fixture_loop", _ROOT / "scripts/db-harness/umf_fixture_loop.py"
)
loop = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(loop)


def test_every_operation_case_passes():
    assert loop.load_cases(_ROOT / "fixtures", "operation")
    assert loop.run_operation_cases(_ROOT / "fixtures") == []


def test_cases_outside_the_target_are_skipped_with_a_reason():
    cases = loop.load_cases(_ROOT / "fixtures/fixtures-selftest", "database")
    run, skipped = loop.plan(cases, "postgresql")
    assert "database.cases.json#target-postgresql" in [name for name, _ in run]
    assert [entry["case"] for entry in skipped] == ["database.cases.json#target-other-is-skipped"]
    assert "postgresql" in skipped[0]["skipped"] and "other" in skipped[0]["skipped"]
    run, skipped = loop.plan(cases, "other")
    assert [name for name, _ in run if "target" in name] == ["database.cases.json#target-other-is-skipped"]
    assert any("target-postgresql" in entry["case"] for entry in skipped)
