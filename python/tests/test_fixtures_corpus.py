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
