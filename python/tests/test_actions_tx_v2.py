# SPDX-License-Identifier: MIT OR Apache-2.0
"""Schema and fixture integrity tests for umf.actions tx/2, sets/1, and emit/1."""

from __future__ import annotations

import json
from pathlib import Path

import pytest


def _repo_root() -> Path:
    for parent in Path(__file__).resolve().parents:
        if (parent / "spec/extensions/actions").is_dir():
            return parent
    raise AssertionError("UMF repository root not found")


SCHEMA_FILES = (
    "tx-v2.schema.json",
    "sets.schema.json",
    "emit.schema.json",
    "fixture-tx-v2.schema.json",
)


def test_tx_v2_schemas_parse_and_have_expected_ids():
    root = _repo_root() / "spec/extensions/actions"
    expected_ids = {
        "tx-v2.schema.json": "urn:umf:actions:tx:2",
        "sets.schema.json": "urn:umf:actions:sets:1",
        "emit.schema.json": "urn:umf:actions:emit:1",
        "fixture-tx-v2.schema.json": "urn:umf:actions:tx-fixture:1",
    }
    for name in SCHEMA_FILES:
        doc = json.loads((root / name).read_text(encoding="utf-8"))
        assert doc["$schema"] == "https://json-schema.org/draft/2020-12/schema"
        assert doc["$id"] == expected_ids[name]


def test_actions_tx_fixtures_validate_against_schema():
    jsonschema = pytest.importorskip("jsonschema")
    referencing = pytest.importorskip("referencing")

    root = _repo_root()
    schema_dir = root / "spec/extensions/actions"
    resources = []
    loaded: dict[str, dict] = {}
    for name in SCHEMA_FILES:
        doc = json.loads((schema_dir / name).read_text(encoding="utf-8"))
        jsonschema.Draft202012Validator.check_schema(doc)
        loaded[name] = doc
        resources.append((doc["$id"], referencing.Resource.from_contents(doc)))

    registry = referencing.Registry().with_resources(resources)
    validator = jsonschema.Draft202012Validator(
        loaded["fixture-tx-v2.schema.json"], registry=registry
    )

    fixture_dir = root / "fixtures/actions-tx"
    fixtures = sorted(fixture_dir.glob("*.json"))
    assert {p.name for p in fixtures} >= {
        "submit-week.json",
        "horizon-and-binding.json",
        "sets-index-and-limits.json",
        "emit-rollback.json",
    }
    for path in fixtures:
        doc = json.loads(path.read_text(encoding="utf-8"))
        errors = list(validator.iter_errors(doc))
        assert not errors, f"{path.name} failed schema validation: {errors}"


def test_tx_v2_contracts_and_links_exist():
    root = _repo_root()
    contracts = root / "docs/helix/02-design/contracts"
    for name in (
        "CONTRACT-911-transactional-action-profile-v2.md",
        "CONTRACT-912-set-selecting-action-effects.md",
        "CONTRACT-913-action-emit-effect.md",
    ):
        assert (contracts / name).is_file(), f"missing {name}"
