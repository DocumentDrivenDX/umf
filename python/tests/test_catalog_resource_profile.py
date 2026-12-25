# SPDX-License-Identifier: MIT OR Apache-2.0
import json
from pathlib import Path

import pytest
from umf import (
    Document,
    catalog_resource_profile,
    execute_adapter,
    read_document,
    read_json_value,
    validate_document,
    write_document,
)
from umf._rust import UmfCoreError

ROOT = Path(__file__).resolve().parents[2]


@pytest.fixture(scope="module")
def catalog():
    document = json.loads((ROOT / "fixtures/ddd/sales.json").read_text())
    document["modules"][0]["elements"] += [
        {
            "id": f"Field{index}",
            "name": f"Field{index}",
            "kind": "field",
            "scalarType": "string",
            "extensions": {},
            "labels": ["example"] * 100,
        }
        for index in range(1_000)
    ]
    return document


def inspect(document, **controls):
    return execute_adapter("ddd-json-schema-projection", "inspectDdd", document=document, **controls)


def assert_limit(call, *args, **kwargs):
    with pytest.raises(UmfCoreError) as raised:
        call(*args, **kwargs)
    assert raised.value.code == "LIMIT"


def test_catalog_document_is_read_and_validated_only_inside_the_scope(catalog):
    text = json.dumps(catalog)

    def assert_ordinary_limit():
        assert_limit(read_json_value, text)
        assert_limit(read_document, text)
        assert_limit(validate_document, catalog)
        assert_limit(inspect, catalog)
        with pytest.raises(ValueError, match="value limit exceeded"):
            Document.model_validate(catalog)

    assert_ordinary_limit()
    with catalog_resource_profile():
        assert read_json_value(text) == catalog
        document = read_document(text)
        assert document.to_dict() == catalog
        assert validate_document(document).valid
        assert json.loads(write_document(document)) == catalog
        assert inspect(catalog)["valid"]
        assert inspect(catalog, meter=lambda amount: None)["valid"]
        with catalog_resource_profile():
            pass
        assert read_json_value(text) == catalog
    assert_ordinary_limit()

    with pytest.raises(RuntimeError), catalog_resource_profile():
        raise RuntimeError("stop")
    assert_limit(validate_document, catalog)


def test_catalog_scope_refuses_more_than_one_million_values(catalog):
    oversized = {**catalog, "values": [0] * 1_000_000}
    with catalog_resource_profile():
        assert len(read_json_value(json.dumps([0] * 999_999))) == 999_999
        assert_limit(read_json_value, json.dumps([0] * 1_000_000))
        assert_limit(validate_document, oversized)
        assert_limit(inspect, oversized)


def test_catalog_scope_still_reports_a_duplicate_element(catalog):
    module = catalog["modules"][0]
    duplicated = {**catalog, "modules": [{**module, "elements": [*module["elements"], module["elements"][-1]]}]}
    with catalog_resource_profile():
        for diagnostics in (
            [item.code for item in validate_document(read_document(json.dumps(duplicated))).diagnostics],
            [item["code"] for item in inspect(duplicated)["diagnostics"]],
        ):
            assert "DUPLICATE_ELEMENT" in diagnostics
