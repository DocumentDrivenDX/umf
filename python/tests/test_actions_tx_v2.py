# SPDX-License-Identifier: MIT OR Apache-2.0
"""Schema and fixture integrity tests for umf.actions tx/2 and action effect profiles."""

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
    "insert.schema.json",
    "read.schema.json",
    "patch.schema.json",
    "merge.schema.json",
    "fixture-tx-v2.schema.json",
)


def test_tx_v2_schemas_parse_and_have_expected_ids():
    root = _repo_root() / "spec/extensions/actions"
    expected_ids = {
        "tx-v2.schema.json": "urn:umf:actions:tx:2",
        "sets.schema.json": "urn:umf:actions:sets:1",
        "emit.schema.json": "urn:umf:actions:emit:1",
        "insert.schema.json": "urn:umf:actions:insert:1",
        "read.schema.json": "urn:umf:actions:read:1",
        "patch.schema.json": "urn:umf:actions:patch:1",
        "merge.schema.json": "urn:umf:actions:merge:1",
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
        "insert-and-merge.json",
        "read-and-exists.json",
        "json-patch.json",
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
        "CONTRACT-914-action-insert-effect.md",
        "CONTRACT-915-action-read-and-lookup.md",
        "CONTRACT-916-action-json-patch.md",
        "CONTRACT-917-action-merge-rules.md",
    ):
        assert (contracts / name).is_file(), f"missing {name}"


def test_actions_schemas_enforce_profile_rules():
    jsonschema = pytest.importorskip("jsonschema")
    referencing = pytest.importorskip("referencing")

    schema_dir = _repo_root() / "spec/extensions/actions"
    resources = []
    loaded: dict[str, dict] = {}
    for name in SCHEMA_FILES:
        doc = json.loads((schema_dir / name).read_text(encoding="utf-8"))
        loaded[name] = doc
        resources.append((doc["$id"], referencing.Resource.from_contents(doc)))
    registry = referencing.Registry().with_resources(resources)

    def make_validator(schema_name: str, def_name: str):
        return jsonschema.Draft202012Validator(
            {"$ref": f"{loaded[schema_name]['$id']}#/$defs/{def_name}"},
            registry=registry,
        )

    # Composite cursor and step.last
    invoke_v = make_validator("tx-v2.schema.json", "invokeRequest")
    assert list(
        invoke_v.iter_errors(
            {
                "key": "K1",
                "issued_at": "2026-01-15T12:00:00Z",
                "inputs": {},
                "cursor": {"account": "a1", "seq": 42},
            }
        )
    ) == []
    step_v = make_validator("tx-v2.schema.json", "stepResult")
    assert list(
        step_v.iter_errors(
            {"matched": 2, "more": True, "last": {"account": "a1", "seq": 42}}
        )
    ) == []

    for integer in (42.0, -(2**53 - 1), 2**53 - 1):
        assert invoke_v.is_valid({"inputs": {}, "cursor": integer})
        assert step_v.is_valid({"matched": 1, "more": False, "last": integer})
    for out_of_domain in (42.5, -(2**53), 2**53 + 1, 2**63):
        assert not invoke_v.is_valid({"inputs": {}, "cursor": out_of_domain})
        assert not step_v.is_valid({"matched": 1, "more": False, "last": out_of_domain})

    # expect requires min or max even when on_unmet is set
    expect_v = make_validator("sets.schema.json", "expect")
    assert list(expect_v.iter_errors({"min": 1, "on_unmet": "report"})) == []
    assert list(expect_v.iter_errors({"on_unmet": "report"})) != []

    # patchOp JSON Pointer validation
    patch_op_v = make_validator("patch.schema.json", "patchOp")
    assert list(patch_op_v.iter_errors({"set": "/a~1b/c", "value": 1})) == []
    assert list(patch_op_v.iter_errors({"set": "no-leading-slash", "value": 1})) != []
    assert list(patch_op_v.iter_errors({"append": "/arr", "value": 1, "keep_last": 0})) != []

    # fieldMergeDecl enforces type compatibility
    merge_field_v = make_validator("merge.schema.json", "fieldMergeDecl")
    assert list(merge_field_v.iter_errors({"type": "text_set", "merge": "add_only"})) == []
    assert list(merge_field_v.iter_errors({"type": "int", "merge": "add_only"})) != []
    assert list(merge_field_v.iter_errors({"type": "timestamp", "merge": "non_decreasing"})) == []
    assert list(merge_field_v.iter_errors({"type": "text", "merge": "non_decreasing"})) != []

    # selectEffect and readEffect limits
    select_v = make_validator("read.schema.json", "selectEffect")
    assert (
        list(
            select_v.iter_errors(
                {
                    "id": "q1",
                    "kind": "select",
                    "record": "entries",
                    "aggregate": {"n": "count", "p95": {"percentile": ["ms", 0.95]}},
                    "group_by": ["week"],
                    "limit": 100,
                }
            )
        )
        == []
    )
    assert (
        list(
            select_v.iter_errors(
                {"id": "q1", "kind": "select", "record": "entries", "limit": 1001}
            )
        )
        != []
    )

