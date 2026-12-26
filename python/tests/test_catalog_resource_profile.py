# SPDX-License-Identifier: MIT OR Apache-2.0
import asyncio
import json
from concurrent.futures import ThreadPoolExecutor
from contextvars import copy_context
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


def count_values(value):
    children = value.values() if isinstance(value, dict) else value if isinstance(value, list) else ()
    return 1 + sum(map(count_values, children))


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


def test_catalog_scope_belongs_to_the_task_that_entered_it():
    text = json.dumps([0] * 100_000)

    async def main():
        entered, waiting, closed = asyncio.Event(), asyncio.Event(), asyncio.Event()

        async def other():
            await entered.wait()
            assert_limit(read_json_value, text)

        async def child():
            assert_limit(read_json_value, text)
            waiting.set()
            await closed.wait()
            assert_limit(read_json_value, text)

        async with asyncio.TaskGroup() as tasks:
            running = tasks.create_task(other())
            with catalog_resource_profile():
                tasks.create_task(child())
                entered.set()
                await running
                await waiting.wait()
                assert len(read_json_value(text)) == 100_000
            assert_limit(read_json_value, text)
            closed.set()

    asyncio.run(main())
    with catalog_resource_profile():
        asyncio.run(main())


def test_catalog_scope_belongs_to_the_task_without_asyncio():
    text = json.dumps([0] * 100_000)

    def child():
        assert_limit(read_json_value, text)
        with catalog_resource_profile():
            yield
            assert len(read_json_value(text)) == 100_000
        assert_limit(read_json_value, text)
        yield
        assert_limit(read_json_value, text)

    with catalog_resource_profile():
        context, task = copy_context(), child()
        context.run(next, task)
        assert len(read_json_value(text)) == 100_000
        context.run(next, task)
        assert len(read_json_value(text)) == 100_000
    assert_limit(read_json_value, text)
    context.run(next, task, None)


def test_catalog_scope_is_not_visible_in_a_second_thread():
    text = json.dumps([0] * 100_000)
    with ThreadPoolExecutor(1) as worker:
        with catalog_resource_profile():
            worker.submit(copy_context().run, assert_limit, read_json_value, text).result()
            assert len(read_json_value(text)) == 100_000
        worker.submit(assert_limit, read_json_value, text).result()


def test_catalog_scope_refuses_more_than_one_million_values(catalog):
    room = 1_000_000 - count_values(catalog) - 1
    largest = {**catalog, "values": [0] * room}
    oversized = {**catalog, "values": [0] * (room + 1)}
    with catalog_resource_profile():
        assert len(read_json_value(json.dumps([0] * 999_999))) == 999_999
        assert_limit(read_json_value, json.dumps([0] * 1_000_000))
        assert_limit(validate_document, oversized)
        assert inspect(largest)["valid"]
        assert inspect(largest, meter=lambda amount: None)["valid"]
        assert_limit(inspect, oversized)


def test_catalog_scope_still_reports_a_duplicate_element(catalog):
    module, *others = catalog["modules"]
    duplicated = {**catalog, "modules": [{**module, "elements": [*module["elements"], module["elements"][-1]]}, *others]}
    with catalog_resource_profile():
        for diagnostics in (
            [item.code for item in validate_document(read_document(json.dumps(duplicated))).diagnostics],
            [item["code"] for item in inspect(duplicated)["diagnostics"]],
        ):
            assert "DUPLICATE_ELEMENT" in diagnostics


def test_catalog_scope_raises_validation_instruction_ceiling():
    fixture = json.loads((ROOT / "fixtures/metamodel/catalog-scope-conformance.json").read_text())
    case = next(item for item in fixture["cases"] if item["id"] == "over-5000000-instructions/inside-scope")
    elements = []
    for record in range(case["records"]):
        elements.append({"id": f"r{record}", "kind": "record", "extensions": {}})
        for field in range(case["fieldsPerRecord"]):
            elements.append({**case["fieldProperties"], "id": f"r{record}f{field}", "kind": "field", "extensions": {}})
    document = {
        "umf": "0.10.0", "id": "catalog", "vocabularies": {},
        "modules": [{"id": "m", "namespace": "m", "elements": elements}],
    }
    assert count_values(document) < 100_000
    for scoped in (False, True, False):
        if scoped:
            with catalog_resource_profile():
                validation = validate_document(document)
                assert validation.valid and validation.complete
        else:
            with pytest.raises(UmfCoreError, match="Constraint instruction limit exceeded") as raised:
                validate_document(document)
            assert raised.value.code == "LIMIT"
