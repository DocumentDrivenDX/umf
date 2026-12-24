# SPDX-License-Identifier: MIT OR Apache-2.0
"""The database harness's reporting and exit codes, with the database stubbed out."""
import importlib.util
import json
import sys
from pathlib import Path

import pytest

pytest.importorskip("psycopg")
_ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(_ROOT / "scripts/db-harness"))
_SPEC = importlib.util.spec_from_file_location("umf_db_harness_run", _ROOT / "scripts/db-harness/run.py")
harness = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(harness)


def corpus(tmp_path, cases):
    (tmp_path / "x.cases.json").write_text(json.dumps({"profile": "umf.fixtures/1", "corpus": "t", "version": "9", "cases": cases}))
    return tmp_path


def case(id, expect, **extra):
    return {"kind": "database", "id": id, "statements": [{"sql": "SELECT 1"}], "expect": expect, **extra}


@pytest.fixture
def stubbed(monkeypatch):
    monkeypatch.setattr(harness, "install", lambda dsn, document: None)
    monkeypatch.setattr(harness, "run_statements", lambda dsn, statements: [])
    monkeypatch.setattr(harness, "server_version", lambda dsn: "18.0")

    def stub(observed):
        monkeypatch.setattr(harness, "observe", lambda dsn, case, providers: observed)

    return stub


def main(tmp_path, capsys, *extra):
    code = harness.main(["--dsn", "unused", "--corpus", str(tmp_path), "--log", str(tmp_path / "log.json"), *extra])
    return code, capsys.readouterr().out, json.loads((tmp_path / "log.json").read_text())


def test_passing_and_skipped_cases_exit_zero_and_the_log_names_the_run(tmp_path, capsys, stubbed):
    stubbed({"rows": []})
    corpus(tmp_path, [case("ok", {"rows": []}), case("elsewhere", {"rows": []}, targets=["other"]), case("lowered", {"rows": []}, statements=[{"lowered": {}}])])
    code, out, log = main(tmp_path, capsys)
    assert code == 0 and "2 skipped" in out
    skipped = {entry["case"]: entry["skipped"] for entry in log["results"] if "skipped" in entry}
    assert skipped == {
        "x.cases.json#elsewhere": "target postgresql is not in ['other']",
        "x.cases.json#lowered": "needs --lowerer, which was not given",
    }
    assert log["target"] == "postgresql" and log["server_version"] == "18.0"
    assert log["corpora"] == [{"file": "x.cases.json", "corpus": "t", "version": "9"}]
    assert not any(entry.get("pass") for entry in log["results"] if "skipped" in entry)


def test_a_run_where_no_case_ran_exits_one(tmp_path, capsys, stubbed):
    stubbed({"rows": []})
    corpus(tmp_path, [case("elsewhere", {"rows": []}, targets=["other"])])
    code, out, _ = main(tmp_path, capsys)
    assert code == 1 and "0 passed, 0 failed, 1 skipped" in out


def test_a_difference_exits_one(tmp_path, capsys, stubbed):
    stubbed({"rows": [{"n": 2}]})
    corpus(tmp_path, [case("differs", {"rows": [{"n": 1}]})])
    code, out, log = main(tmp_path, capsys)
    assert code == 1 and "FAIL x.cases.json#differs" in out and log["results"][0]["differences"]


def test_a_refused_comparison_exits_one(tmp_path, capsys, stubbed):
    stubbed({"rows": []})
    corpus(tmp_path, [case("typo", {"rows": [], "unorderd": True})])
    code, out, log = main(tmp_path, capsys)
    assert code == 1 and "unknown member unorderd" in log["results"][0]["error"]


def test_a_failing_teardown_fails_the_case_and_keeps_its_result(tmp_path, capsys, stubbed, monkeypatch):
    stubbed({"rows": []})
    monkeypatch.setattr(harness, "run_statements", lambda dsn, statements: ["DROP x: boom"] if statements else [])
    corpus(tmp_path, [case("td", {"rows": []}, teardown=["DROP x"])])
    code, _, log = main(tmp_path, capsys)
    result = log["results"][0]
    assert code == 1 and result["pass"] is False and result["differences"] == [] and "teardown failed" in result["error"]


def test_same_named_files_in_different_directories_are_separate_and_torn_down_in_order(tmp_path, capsys, monkeypatch):
    events = []
    monkeypatch.setattr(harness, "install", lambda dsn, document: events.append(("install", document["model"][0])))
    monkeypatch.setattr(harness, "run_statements", lambda dsn, statements: events.append(("teardown", statements[0])) or [] if statements else [])
    monkeypatch.setattr(harness, "server_version", lambda dsn: "18.0")
    monkeypatch.setattr(harness, "observe", lambda dsn, case, providers: events.append(("case", case["id"])) or {"rows": []})
    for name in "ab":
        (tmp_path / name).mkdir()
        (tmp_path / name / "same.cases.json").write_text(json.dumps({
            "profile": "umf.fixtures/1", "corpus": "t", "version": "1", "model": [f"model {name}"], "teardown": [f"drop {name}"],
            "cases": [case(f"{name}1", {"rows": []}), case(f"{name}2", {"rows": []})]}))
    code, _, log = main(tmp_path, capsys)
    assert code == 0
    assert events == [
        ("install", "model a"), ("case", "a1"), ("case", "a2"), ("teardown", "drop a"),
        ("install", "model b"), ("case", "b1"), ("case", "b2"), ("teardown", "drop b"),
    ]
    assert [entry["case"] for entry in log["results"]] == ["a/same.cases.json#a1", "a/same.cases.json#a2", "b/same.cases.json#b1", "b/same.cases.json#b2"]


def test_a_file_is_torn_down_even_when_its_install_fails(tmp_path, capsys, monkeypatch):
    torn = []
    def broken(dsn, document):
        raise RuntimeError("no model")
    monkeypatch.setattr(harness, "install", broken)
    monkeypatch.setattr(harness, "run_statements", lambda dsn, statements: torn.extend(statements) or [])
    monkeypatch.setattr(harness, "server_version", lambda dsn: "18.0")
    (tmp_path / "x.cases.json").write_text(json.dumps({"profile": "umf.fixtures/1", "corpus": "t", "version": "1", "teardown": ["drop"], "cases": [case("one", {"rows": []})]}))
    code, _, log = main(tmp_path, capsys)
    assert code == 1 and torn == ["drop"] and "install failed: no model" in log["results"][0]["error"]
