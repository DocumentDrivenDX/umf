# SPDX-License-Identifier: MIT OR Apache-2.0
"""Conformance of umf.workflow with the Rust and TypeScript workflow suites.

The cases mirror crates/umf-core/tests/workflow.rs and scripts/workflow-browser.ts for
the operations that the binding exposes (inspect, compile, elapsed durations), over the
same reply fixture.
"""

import copy
import json
from pathlib import Path
from typing import Any

import pytest
from umf import workflow
from umf.workflow import CORRELATED_PROFILE, PROFILE

FIXTURE = Path(__file__).resolve().parents[2] / "crates/umf-core/tests/fixtures/workflow/reply.json"
REPLY = FIXTURE.read_bytes()
REPLY_TEXT = REPLY.decode("utf-8")


def source(value: dict[str, Any]) -> bytes:
    return json.dumps(value).encode("utf-8")


def fixture() -> dict[str, Any]:
    return copy.deepcopy(json.loads(REPLY_TEXT))


def codes(result: Any) -> list[str]:
    assert result["ok"] is False
    return [finding["code"] for finding in result["findings"]]


def test_correlated_fixture_compiles_with_pinned_identity() -> None:
    result = workflow.compile_workflow(REPLY, CORRELATED_PROFILE)
    assert result["ok"] is True
    value = result["value"]
    assert (value["id"], value["version"], value["entry"]) == ("follow-up", "1.0.0", "send")
    assert value["profile"] == CORRELATED_PROFILE
    assert value["effectRevisions"] == [["mail.send", "a" * 64]]
    assert value["sourceDigest"] != value["definitionDigest"]
    assert json.loads(value["loweredSource"])["id"] == "follow-up"
    assert workflow.compile_workflow(REPLY, CORRELATED_PROFILE) == result


def test_base_profile_refuses_the_correlated_fixture() -> None:
    assert workflow.compile_workflow(REPLY, PROFILE)["ok"] is False


def test_inspection_keeps_exact_source_and_names_the_unknown_member() -> None:
    text = REPLY_TEXT.replace(
        '"kind": "count"', '"kind": "count", "unknown/~": 900719925474099300001', 1
    )
    inspected = workflow.inspect_workflow(text.encode("utf-8"))
    assert inspected["ok"] is True
    assert inspected["value"]["source"] == text
    assert inspected["value"]["complete"] is False
    assert [f["path"] for f in inspected["value"]["findings"]] == ["/steps/1/for/unknown~1~0"]
    refused = workflow.compile_workflow(text.encode("utf-8"), CORRELATED_PROFILE)
    assert refused["ok"] is False
    assert refused["findings"] == inspected["value"]["findings"]


def test_pristine_source_is_complete() -> None:
    inspected = workflow.inspect_workflow(REPLY)
    assert inspected["ok"] is True
    assert inspected["value"] == {"source": REPLY_TEXT, "complete": True, "findings": []}


def test_duplicate_member_is_refused_by_inspection() -> None:
    text = REPLY_TEXT.replace('"id": "follow-up"', '"id": "other", "id": "follow-up"', 1)
    assert workflow.inspect_workflow(text.encode("utf-8"))["ok"] is False


def test_non_utf8_source_is_refused() -> None:
    assert workflow.inspect_workflow(b"\xff\xfe")["ok"] is False


def test_fixed_span_normalizes_in_the_lowered_identity_only() -> None:
    base = workflow.compile_workflow(REPLY, CORRELATED_PROFILE)
    equivalent_text = REPLY_TEXT.replace(
        '{"kind": "count", "count": "90", "unit": "fixed-day"}',
        '{"kind": "elapsed", "text": "PT2160H"}',
    )
    assert equivalent_text != REPLY_TEXT
    equivalent = workflow.compile_workflow(equivalent_text.encode("utf-8"), CORRELATED_PROFILE)
    assert base["ok"] and equivalent["ok"]
    assert base["value"]["sourceDigest"] != equivalent["value"]["sourceDigest"]
    assert base["value"]["definitionDigest"] == equivalent["value"]["definitionDigest"]
    assert base["value"]["loweredSource"] == equivalent["value"]["loweredSource"]

    changed = fixture()
    changed["effects"][0]["binding"]["revision"] = "b" * 64
    other = workflow.compile_workflow(source(changed), CORRELATED_PROFILE)
    assert other["ok"]
    assert other["value"]["definitionDigest"] != base["value"]["definitionDigest"]


def static_cases() -> list[tuple[str, dict[str, Any]]]:
    cases: list[tuple[str, dict[str, Any]]] = []

    def case(expected: str) -> dict[str, Any]:
        value = fixture()
        cases.append((expected, value))
        return value

    case("SUCCESSOR")["steps"][1]["timeout"] = "absent"
    case("CYCLE")["steps"][1]["timeout"] = "send"
    case("UNREACHABLE")["steps"].append({"id": "orphan", "kind": "exit", "disposition": "complete"})
    case("DUPLICATE")["steps"][4]["id"] = "complete"
    del case("SHAPE")["steps"][2]["else"]
    case("OUTCOME")["steps"][0]["routes"][2]["outcome"] = "bogus"
    del case("OUTCOME")["effects"][0]["outcomes"][2]
    case("WAIT")["steps"][1]["until"] = "2026-01-01T00:00:00Z"
    presence = case("PRESENCE")["steps"][2]["cases"][0]
    presence["when"] = presence["when"]["clauses"][1]
    case("PREDICATE_TYPE")["steps"][2]["cases"][0]["when"]["clauses"][1]["terms"][1] = {
        "kind": "literal",
        "type": "integer",
        "value": "1",
    }
    case("FIELD")["guards"][0]["scope"] = "entry"
    case("PROFILE")["profile"] = PROFILE
    return cases


@pytest.mark.parametrize(("expected", "value"), static_cases())
def test_static_checks_cover_graph_types_presence_and_total_routes(
    expected: str, value: dict[str, Any]
) -> None:
    inspected = workflow.inspect_workflow(source(value))
    assert inspected["ok"] is False, expected
    assert expected in codes(inspected)


def test_cycle_is_also_refused_by_compilation() -> None:
    value = fixture()
    value["steps"][1]["timeout"] = "send"
    assert codes(workflow.compile_workflow(source(value), CORRELATED_PROFILE))[0] == "CYCLE"


def test_elapsed_duration_parses_to_canonical_nanoseconds() -> None:
    assert workflow.parse_elapsed_duration("PT0.000000001S") == {
        "ok": True,
        "value": {
            "profile": "umf.exact-duration/1",
            "originalText": "PT0.000000001S",
            "nanoseconds": "1",
        },
    }
    day = workflow.parse_elapsed_duration("PT2160H")
    assert day["ok"] is True and day["value"]["nanoseconds"] == str(2160 * 3600 * 10**9)


def test_calendar_durations_are_refused() -> None:
    refused = workflow.parse_elapsed_duration("P1M")
    assert refused["ok"] is False
    assert codes(refused) == ["DURATION"]
    assert refused["findings"][0]["path"] == ""


def test_engine_mirrors_the_module_functions() -> None:
    engine = workflow.create_workflow_engine()
    assert engine.compile_workflow(REPLY, CORRELATED_PROFILE) == workflow.compile_workflow(
        REPLY, CORRELATED_PROFILE
    )
    assert engine.inspect_workflow(REPLY) == workflow.inspect_workflow(REPLY)
    assert engine.parse_elapsed_duration("PT5S")["ok"] is True


# --- Decision functions: the shared vectors that the Rust and TypeScript suites also run ---

VECTORS = json.loads((FIXTURE.parent / "decisions.json").read_text("utf-8"))


def _decision(function: str, source_bytes: bytes, profile: Any, request: Any) -> Any:
    engine = workflow.create_workflow_engine()
    if function == "compileWorkflow":
        return engine.compile_workflow(source_bytes, profile)
    call = {
        "initialWorkflowRunState": engine.initial_workflow_run_state,
        "admitWorkflow": engine.admit_workflow,
        "snapshotWorkflowRunState": engine.snapshot_workflow_run_state,
        "matchWorkflowGuard": engine.match_workflow_guard,
        "selectWorkflowBranch": engine.select_workflow_branch,
        "prepareWorkflowSet": engine.prepare_workflow_set,
        "prepareWorkflowEffect": engine.prepare_workflow_effect,
        "compareWorkflowEffect": engine.compare_workflow_effect,
        "observeWorkflowEffect": engine.observe_workflow_effect,
        "registerWorkflowWait": engine.register_workflow_wait,
        "resolveWorkflowWait": engine.resolve_workflow_wait,
        "prepareWorkflowSuppression": engine.prepare_workflow_suppression,
        "assessWorkflowEvidence": engine.assess_workflow_evidence,
        "checkWorkflowEffectOutcome": engine.check_workflow_effect_outcome,
        "prepareWorkflowIntervention": engine.prepare_workflow_intervention,
        "compareWorkflowIntervention": engine.compare_workflow_intervention,
    }[function]
    return call(source_bytes, profile, request)


@pytest.mark.parametrize("case", VECTORS["cases"], ids=[case["name"] for case in VECTORS["cases"]])
def test_shared_decision_vectors(case: dict[str, Any]) -> None:
    entry = VECTORS["sources"][case["source"]]
    source_bytes = (FIXTURE.parent / entry["file"]).read_bytes()
    result = _decision(case["function"], source_bytes, entry["profile"], case.get("request"))
    if "expectMessage" in case:
        messages = case["expectMessage"]
        assert "expectError" in case, "expectMessage needs expectError"
        assert isinstance(messages, list) and all(isinstance(part, str) for part in messages)
        assert len(messages) == len(case["expectError"]), "expectMessage needs one string per finding"
    if "expectError" in case:
        assert result["ok"] is False
        findings = result["findings"]
        assert [{"code": f["code"], "path": f["path"]} for f in findings] == case["expectError"]
        if "expectMessage" in case:
            for part, finding in zip(case["expectMessage"], findings, strict=True):
                assert part in finding["message"]
    else:
        assert result == case["expect"]


def test_the_shared_vectors_exercise_every_decision_function() -> None:
    used = {case["function"] for case in VECTORS["cases"]} - {"compileWorkflow"}
    assert len(used) == 16
    engine = workflow.create_workflow_engine()
    for name in (
        "admit_workflow",
        "initial_workflow_run_state",
        "snapshot_workflow_run_state",
        "match_workflow_guard",
        "select_workflow_branch",
        "prepare_workflow_set",
        "prepare_workflow_effect",
        "compare_workflow_effect",
        "observe_workflow_effect",
        "register_workflow_wait",
        "resolve_workflow_wait",
        "prepare_workflow_suppression",
        "assess_workflow_evidence",
        "check_workflow_effect_outcome",
        "prepare_workflow_intervention",
        "compare_workflow_intervention",
    ):
        assert callable(getattr(engine, name)), name


def test_decisions_are_deterministic_and_keep_no_state() -> None:
    case = next(c for c in VECTORS["cases"] if c["name"].startswith("the earliest event wins"))
    entry = VECTORS["sources"][case["source"]]
    source_bytes = (FIXTURE.parent / entry["file"]).read_bytes()
    first = workflow.resolve_workflow_wait(source_bytes, CORRELATED_PROFILE, case["request"])
    assert workflow.resolve_workflow_wait(source_bytes, CORRELATED_PROFILE, case["request"]) == first
    # Replaying a resolved wait with an extra call is refused, then the plain log works again.
    request: Any = case["request"]
    again: Any = {**request, "calls": [*request["calls"], *request["calls"]]}
    refused = workflow.resolve_workflow_wait(source_bytes, CORRELATED_PROFILE, again)
    assert codes(refused) == ["WAIT_RESOLVED"]
    assert workflow.resolve_workflow_wait(source_bytes, CORRELATED_PROFILE, case["request"]) == first


def test_a_request_that_is_not_json_encodable_is_a_finding() -> None:
    request: Any = {"candidates": [], "history": [], "now": float("nan")}
    refused = workflow.admit_workflow(REPLY, CORRELATED_PROFILE, request)
    assert codes(refused) == ["REQUEST"]
    assert refused["findings"][0]["path"] == ""


def test_a_decision_on_an_unchecked_definition_is_refused() -> None:
    result = workflow.initial_workflow_run_state(REPLY, PROFILE)
    assert codes(result) == ["PROFILE"]


def test_effect_revisions_decode_as_lists() -> None:
    value = workflow.compile_workflow(REPLY, CORRELATED_PROFILE).get("value")
    assert value is not None
    assert value["effectRevisions"] == [["mail.send", "a" * 64]]
