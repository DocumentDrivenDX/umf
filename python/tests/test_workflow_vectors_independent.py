"""Recompute the derivable expectations of the shared workflow vectors without the Rust engine.

The vectors in `crates/umf-core/tests/fixtures/workflow/decisions.json` are run by every host
against the Rust core. This test checks, with only hashlib and plain Python, that the parts
of the expectations that are a function of the fixtures are what they say they are, so a
wrong expectation cannot be blessed by copying the engine's output:

* every `sourceDigest` in an expected result that names a fixture is that fixture's SHA-256;
* every durable record (`format` + `digest`) carries the SHA-256 of its members in the
  documented order as compact JSON;
* every compile result's `steps` equal a walk of the source definition.
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path
from typing import Any

FIXTURES = Path(__file__).resolve().parents[2] / "crates/umf-core/tests/fixtures/workflow"
VECTORS = json.loads((FIXTURES / "decisions.json").read_text("utf-8"))
SOURCES = {name: (FIXTURES / spec["file"]).read_bytes() for name, spec in VECTORS["sources"].items()}
SOURCE_DIGESTS = {hashlib.sha256(data).hexdigest() for data in SOURCES.values()}


def sha(parts: Any) -> str:
    return hashlib.sha256(json.dumps(parts, separators=(",", ":"), ensure_ascii=False).encode()).hexdigest()


def pin_parts(pin: dict[str, Any]) -> list[str]:
    return [pin["workflow"], pin["version"], pin["sourceDigest"], pin["record"], pin["id"]]


def expected_digest(record: dict[str, Any]) -> str:
    fmt = record["format"]
    if fmt == "umf.workflow.intent/1":
        return sha([fmt, record["identity"], record["bodyDigest"], record["action"], record["actionRevision"]])
    if fmt == "umf.workflow.wait-registration/1":
        key = record.get("key")
        return sha(
            [
                fmt,
                record["step"],
                pin_parts(record["enrollment"]),
                record["ordinal"],
                record["previous"],
                record["registered"],
                None if key is None else [key["type"], key["value"]],
            ]
        )
    assert fmt == "umf.workflow.intervention/1", fmt
    target = record["target"]
    return sha([fmt, record["id"], record["kind"], pin_parts(record["original"]), None if target is None else pin_parts(target)])


def walk(node: Any):
    yield node
    if isinstance(node, dict):
        for value in node.values():
            yield from walk(value)
    elif isinstance(node, list):
        for value in node:
            yield from walk(value)


def steps_of(definition: dict[str, Any]) -> list[dict[str, Any]]:
    out = []
    for step in definition["steps"]:
        kind = step["kind"]
        if kind == "set":
            nxt = [step["next"]]
        elif kind == "effect":
            nxt = [step["next"]] if "next" in step else [route["next"] for route in step["routes"]]
        elif kind == "branch":
            nxt = [case["next"] for case in step["cases"]] + [step["else"]]
        elif kind == "wait":
            nxt = [step["timeout"]] + ([step["event"]["next"]] if "event" in step else [])
        else:
            nxt = []
        out.append(
            {
                "id": step["id"],
                "kind": kind,
                "successors": list(dict.fromkeys(nxt)),
                "disposition": step.get("disposition"),
            }
        )
    return out


def test_expected_durable_records_carry_the_digest_of_their_members() -> None:
    checked = 0
    for case in VECTORS["cases"]:
        for node in walk(case.get("expect")):
            if isinstance(node, dict) and "format" in node and "digest" in node:
                assert node["digest"] == expected_digest(node), case["name"]
                checked += 1
    assert checked >= 10


def test_expected_pins_name_a_fixture_by_its_source_digest() -> None:
    checked = 0
    for case in VECTORS["cases"]:
        if case["function"] == "compileWorkflow":
            continue
        for node in walk(case.get("expect")):
            if isinstance(node, dict) and "sourceDigest" in node and "definitionDigest" not in node:
                assert node["sourceDigest"] in SOURCE_DIGESTS, case["name"]
                checked += 1
            assert not (isinstance(node, dict) and "definitionDigest" in node and "record" in node), case["name"]
    assert checked >= 10


def test_compile_results_name_the_source_digest_and_the_steps_of_the_definition() -> None:
    compiled = [case for case in VECTORS["cases"] if case["function"] == "compileWorkflow" and "expect" in case]
    assert compiled
    for case in compiled:
        value = case["expect"]["value"]
        data = SOURCES[case["source"]]
        assert value["sourceDigest"] == hashlib.sha256(data).hexdigest(), case["name"]
        assert value["definitionDigest"] == value["loweredDigest"], case["name"]
        assert value["steps"] == steps_of(json.loads(data)), case["name"]
