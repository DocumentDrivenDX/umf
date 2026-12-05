"""Recompute the derivable expectations of the shared workflow vectors without the Rust engine.

The vectors in `crates/umf-core/tests/fixtures/workflow/decisions.json` are run by every host
against the Rust core. This test checks, with only hashlib and plain Python, the parts of the
expected results that are a function of the fixtures, so a wrong expectation cannot be blessed
by copying the engine's output.

What is derived from what:

* record layouts: the member order of each digest is the one the guide
  (`docs/helix/05-deploy/reference/guides/workflows.md`, "Durable records") and the `.d.ts`
  files document, written out below, not read from the Rust code;
* a pin's `sourceDigest`: SHA-256 of the case's own source file bytes (or, for a repin target,
  of the target source text in the same request; admission also echoes the history pins it was given);
* an intent's `identity`: the effect's declared `idempotency.parts` (each part a
  `[name, value]` pair from the pin, step and effect) as compact JSON, and `bodyDigest`: SHA-256
  of the body as compact JSON with sorted keys and `[type, value]` members;
* a compile result's `steps`: a walk of the source definition.

Finding paths and the wait-log decisions are not derived here: they are hand-derived in the
vectors and explained in the pull request that introduced them.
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


def case_source_digests(case: dict[str, Any]) -> set[str]:
    allowed = {hashlib.sha256(SOURCES[case["source"]]).hexdigest()}
    for node in walk(case.get("request")):
        if isinstance(node, dict) and isinstance(node.get("target"), dict) and "source" in node["target"]:
            allowed.add(hashlib.sha256(node["target"]["source"].encode()).hexdigest())
    return allowed


def test_expected_pins_name_the_cases_own_source_by_its_digest() -> None:
    checked = 0
    for case in VECTORS["cases"]:
        if case["function"] in ("compileWorkflow", "admitWorkflow"):
            continue
        allowed = case_source_digests(case)
        for node in walk(case.get("expect")):
            if isinstance(node, dict) and {"workflow", "version", "record", "id"} <= set(node):
                assert "definitionDigest" not in node, case["name"]
                assert node["sourceDigest"] in allowed, case["name"]
                checked += 1
    assert checked >= 13


def test_admission_pins_are_the_cases_own_source_or_the_history_it_was_given() -> None:
    """A new enrollment (`enrollment`, `next`) pins the case's own source; `previous` and the retained
    versions echo the request's history, whose digests the request itself carries."""
    checked = 0
    for case in VECTORS["cases"]:
        value = (case.get("expect") or {}).get("value")
        if case["function"] != "admitWorkflow" or not value:
            continue
        own = hashlib.sha256(SOURCES[case["source"]]).hexdigest()
        history = {row["enrollment"]["sourceDigest"] for row in case["request"]["history"]}
        for admission in value["admissions"]:
            for key, allowed in (("enrollment", {own}), ("next", {own}), ("previous", history)):
                if key in admission:
                    assert "definitionDigest" not in admission[key], case["name"]
                    assert admission[key]["sourceDigest"] in allowed, case["name"]
                    checked += 1
        for retained in value["retainedVersions"]:
            assert "definitionDigest" not in retained, case["name"]
            assert retained["sourceDigest"] in history, case["name"]
            checked += 1
    assert checked >= 8


def test_expected_intents_carry_the_identity_and_body_digest_of_their_inputs() -> None:
    checked = 0
    for case in VECTORS["cases"]:
        value = (case.get("expect") or {}).get("value")
        if case["function"] != "prepareWorkflowEffect" or not value or value.get("kind") != "invocation":
            continue
        request, definition = case["request"], json.loads(SOURCES[case["source"]])
        pin = request["enrollment"]
        effect = next(e for e in definition["effects"] if e["id"] == value["effect"])
        values = {
            "workflow": pin["workflow"],
            "record": pin["record"],
            "enrollment": pin["id"],
            "step": request["step"],
            "effect": effect["id"],
        }
        parts = [[part["source"], values[part["source"]]] for part in effect["idempotency"]["parts"]]
        assert value["identity"] == json.dumps(parts, separators=(",", ":"), ensure_ascii=False), case["name"]
        # The body is the request's own record inputs for the effect's declared body fields, in the
        # order the digest sorts them; compare that, not the engine's echo of it.
        fields = [item["id"] for item in effect["inputs"]]
        body = {name: [request["record"][name]["type"], request["record"][name]["value"]] for name in fields}
        assert body == {name: [item["type"], item["value"]] for name, item in value["body"].items()}, case["name"]
        encoded = json.dumps(body, separators=(",", ":"), ensure_ascii=False, sort_keys=True)
        assert value["bodyDigest"] == hashlib.sha256(encoded.encode()).hexdigest(), case["name"]
        assert value["durable"]["identity"] == value["identity"], case["name"]
        checked += 1
    assert checked == 5


def test_compile_results_name_the_source_digest_and_the_steps_of_the_definition() -> None:
    compiled = [case for case in VECTORS["cases"] if case["function"] == "compileWorkflow" and "expect" in case]
    assert compiled
    for case in compiled:
        value = case["expect"]["value"]
        data = SOURCES[case["source"]]
        assert value["sourceDigest"] == hashlib.sha256(data).hexdigest(), case["name"]
        assert value["definitionDigest"] == value["loweredDigest"], case["name"]
        assert value["steps"] == steps_of(json.loads(data)), case["name"]
