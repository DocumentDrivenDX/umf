# SPDX-License-Identifier: MIT OR Apache-2.0
"""Read-set fixture files conform to their schema, and their models to umf.read-sets 0.1.0."""
import json
from pathlib import Path

import pytest

jsonschema = pytest.importorskip("jsonschema")

ROOT = Path(__file__).resolve().parents[2]
SCHEMAS = ROOT / "spec/extensions/read-sets"
FILES = sorted((ROOT / "fixtures/read-sets").glob("*.cases.json"))


def schema(name):
    return json.loads((SCHEMAS / name).read_text(encoding="utf-8"))


def test_sixteen_fixtures():
    assert len(FILES) == 16


@pytest.mark.parametrize("path", FILES, ids=lambda path: path.name)
def test_fixture_file_matches_its_schema(path):
    document = json.loads(path.read_text(encoding="utf-8"))
    jsonschema.validate(document, schema("fixture-read-set.schema.json"))


@pytest.mark.parametrize("path", FILES, ids=lambda path: path.name)
def test_model_read_sets_match_the_vocabulary_schema(path):
    model = json.loads(path.read_text(encoding="utf-8"))["source"]
    for module in model["modules"]:
        source = module["extensions"].get("umf.read-sets")
        if source is not None:
            jsonschema.validate(source, schema("read-sets-0.1.0.schema.json"))
