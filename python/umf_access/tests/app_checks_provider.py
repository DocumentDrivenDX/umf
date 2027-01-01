# SPDX-License-Identifier: MIT OR Apache-2.0
"""The action provider of the ADR-010 database harness for the database cases of `app.checks` (CONTRACT-092).

`app.load` deploys the lowered select rules and loads the samples; an `app.step` assert reads every record as the
person through the deployed tables and evaluates the rule with `app.evaluate`. An action step binds with
`app.bind`, and a bind the document refuses is decided there. One that binds needs the `tx/2` statement program
that Weft has not prepared yet (SD-038 B2), so it raises `NeedsWeftStatementProgram`.
"""
from __future__ import annotations

import datetime
import decimal

from umf import app

STATE: dict = {}


class NeedsWeftStatementProgram(RuntimeError):
    """An action step that binds needs Weft's statement program for `tx/2` (SD-038 B2; PR 465 'What B2 needs')."""


def configure(document: dict, deploy) -> None:
    STATE.clear()
    STATE.update(document=document, deploy=deploy, deployed=None, lowered=app.lower({"document": document}))


def release() -> None:
    if STATE.get("deployed") is not None:
        STATE["deployed"].drop()
        STATE["deployed"] = None


def plain(value):
    if isinstance(value, decimal.Decimal):
        return format(value, "f")
    if isinstance(value, (datetime.date, datetime.datetime)):
        return value.isoformat()
    return value


def data_of(person: dict) -> dict:
    """The rows this person reads, as `app.evaluate`'s data."""
    document, deployed = STATE["document"], STATE["deployed"]
    module = document["modules"][0]
    fields = {e["id"]: e for e in module["elements"] if e["kind"] == "field"}
    records = {}
    for element in (e for e in module["elements"] if e["kind"] == "record"):
        members = [fields[m["element"]] for m in element["members"]]
        key = fields[element["keys"][0]["fields"][0]["element"]]["name"]
        records[element["name"]] = {
            "key": key,
            "types": {f["name"]: f["scalarType"] for f in members if f["scalarType"] in ("date", "timestamp")},
            "rows": [{k: plain(v) for k, v in row.items()} for row in deployed.read(person, element["id"])],
        }
    return {"records": records}


def evaluate(rule: dict, person: dict, clock) -> object:
    request = {"rule": rule, "data": data_of(person), "scope": {"user": {"key": person["key"], "roles": person["roles"]}}}
    if clock:
        request["clock"] = clock
    result = app.evaluate(request)
    if "value" not in result:
        raise RuntimeError(f"the rule did not evaluate: {result}")
    return result["value"]


def settle(declared: str, observed: str) -> str:
    """`refused` is declared for any failure; every other declaration is compared as given."""
    return "refused" if declared == "refused" and observed != "ok" else observed


def step(action: dict) -> dict:
    person, clock = action["as"], action.get("clock")
    if "assert" in action:
        return {"rows": [{"result": evaluate(action["assert"], person, clock) is True}]}
    if "notified" in action:
        raise NotImplementedError("a step that declares notified messages is not checked by this provider")
    params = dict(action.get("params", {}))
    for name, rule in action.get("bind", {}).items():
        params[name] = evaluate(rule, person, clock)
    bound = app.bind({"document": STATE["document"], "action": action["action"], "identity": person,
                      "params": params, "keys": {}, "issued_at": clock})
    if bound.get("ok") is not True:
        return {"rows": [{"result": settle(action["declared"], bound.get("code") or "INVALID")}]}
    raise NeedsWeftStatementProgram(f"NeedsWeftStatementProgram: {action['action']} binds; running it needs Weft's statement program for tx/2 (SD-038 B2)")


def run(action: dict, connection) -> dict | None:
    if action["name"] == "app.load":
        release()
        rows = {"records": {entry["record"]: {"rows": entry["rows"]} for entry in action["samples"]["records"]}}
        STATE["deployed"] = STATE["deploy"](STATE["document"], STATE["lowered"], rows)
        return None
    if action["name"] == "app.step":
        return step(action)
    raise ValueError(f"unknown app action {action['name']}")
